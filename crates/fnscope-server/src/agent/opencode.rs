//! OpenCode sidecar runtime: one OpenCode server per project scope, one session
//! per fnscope conversation, and our native MCP tool catalog as its tool surface.
//!
//! This module owns process lifecycle, session mapping and OpenCode message polling.
//! It reuses the existing `AgentEvent` store/broadcast stream so the browser drawer
//! and exports keep working unchanged.

use super::opencode_errors::{
    message_error_message, resolve_turn_outcome, session_error_message, sidecar_exited_error,
    step_finish_error, step_reason_is_terminal, timeout_error,
};
use super::opencode_tasks::{tasks_from_tool_output, todos_to_tasks};
use super::opencode_text::{
    clip_label, clip_text, first_string, summarize_thought, tool_error_text,
};
use crate::agent::permission::{self, ServerPermission};
use crate::agent::process::hide_console;
use crate::agent::run::AgentTurnResult;
use crate::agent::stream;
use crate::agent::trace::Tracer;
use crate::assistant::{AssistantUsage, TurnUsage};
use crate::rescan::RescanCoordinator;
use fnscope_agent::events::args_preview;
use fnscope_agent::{
    AgentEvent, CancelToken, Effect, PermissionGate, PermissionReply, TaskItem, ToolCall,
};
use fnscope_store::Store;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Environment switch that selects the OpenCode runtime instead of the Rust loop.
pub const RUNTIME_ENV: &str = "FNSCOPE_AGENT_RUNTIME";
/// Optional explicit OpenCode binary path.
pub const OPENCODE_BIN_ENV: &str = "FNSCOPE_OPENCODE_BIN";
/// Optional `provider/model` override passed to OpenCode prompts.
pub const OPENCODE_MODEL_ENV: &str = "FNSCOPE_OPENCODE_MODEL";
/// Optional agent name (`build`, `plan`, ...) passed to OpenCode prompts.
pub const OPENCODE_AGENT_ENV: &str = "FNSCOPE_OPENCODE_AGENT";
/// Optional override for the tool interface (`mcp`, `cli`, `both` or `code`).
pub const OPENCODE_TOOL_MODE_ENV: &str = "FNSCOPE_OPENCODE_TOOL_MODE";
/// Pinned OpenCode release provisioned by one-click install and bundled discovery.
pub const OPENCODE_PINNED_VERSION: &str = "1.19.5";
/// Temp root holding per-scope OpenCode sidecar configs, logs and traces.
const SIDECAR_TEMP_DIR: &str = "fnscope-opencode";
/// Upper bound for one OpenCode turn.
const TURN_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// Poll interval while watching one OpenCode session when the SSE stream is unavailable.
const POLL_INTERVAL: Duration = Duration::from_millis(300);
/// How often the sidecar is reconciled by polling while SSE is delivering live events.
const RECONCILE_INTERVAL: Duration = Duration::from_millis(1000);

use super::sidecar_errors::{is_retryable_sidecar_error, sidecar_unavailable};

/// Normalizes a saved runtime preference to `auto`, `opencode` or `builtin`.
pub fn normalize_preference(value: &str) -> String {
    match value.trim().to_ascii_lowercase().as_str() {
        "opencode" | "sidecar" => "opencode".to_owned(),
        "builtin" | "rust" | "legacy" | "off" => "builtin".to_owned(),
        _ => "auto".to_owned(),
    }
}

/// Resolved runtime settings, read once when the server starts.
#[derive(Clone, Debug)]
pub struct OpencodeSettings {
    /// Explicit `FNSCOPE_AGENT_RUNTIME` override, when present.
    pub env_override: Option<bool>,
    /// Path/command of the OpenCode binary.
    pub opencode_bin: PathBuf,
    /// True when a usable OpenCode binary was discovered.
    pub available: bool,
    /// Optional `provider/model` prompt override.
    pub model: Option<(String, String)>,
    /// OpenCode agent name.
    pub agent: String,
    /// Optional `FNSCOPE_OPENCODE_TOOL_MODE` override (`mcp`, `cli`, `both` or `code`).
    pub tool_mode: Option<String>,
}

impl OpencodeSettings {
    /// Reads the runtime switch and binary overrides from the environment.
    pub fn from_env() -> Self {
        let env_override = env::var(RUNTIME_ENV)
            .ok()
            .map(|value| value.trim().to_ascii_lowercase())
            .filter(|value| !value.is_empty())
            .and_then(|value| match value.as_str() {
                "opencode" | "sidecar" => Some(true),
                "builtin" | "rust" | "legacy" | "off" => Some(false),
                _ => None,
            });
        let explicit_bin = env::var(OPENCODE_BIN_ENV)
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .map(PathBuf::from);
        let (opencode_bin, available) = match explicit_bin {
            Some(path) => (path, true),
            None => match resolve_opencode_binary() {
                Some(path) => (path, true),
                None => (PathBuf::from("opencode"), false),
            },
        };
        let model = env::var(OPENCODE_MODEL_ENV)
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .and_then(|value| {
                value
                    .split_once('/')
                    .map(|(provider, model)| (provider.to_owned(), model.to_owned()))
            });
        let agent = env::var(OPENCODE_AGENT_ENV)
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "build".to_owned());
        let tool_mode = env::var(OPENCODE_TOOL_MODE_ENV)
            .ok()
            .map(|value| value.trim().to_ascii_lowercase())
            .filter(|value| matches!(value.as_str(), "mcp" | "cli" | "both" | "code"));
        Self {
            env_override,
            opencode_bin,
            available,
            model,
            agent,
            tool_mode,
        }
    }
}

/// Finds an OpenCode binary suitable for the current host.
///
/// Order: a previously installed/registered binary; a sibling binary bundled
/// next to the fnscope executable; `FNSCOPE_OPENCODE_BIN`; the user's native
/// `~/.opencode/bin`; then PATH (Windows npm shim skipped on Unix).
fn resolve_opencode_binary() -> Option<PathBuf> {
    let explicit = env::var(OPENCODE_BIN_ENV)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    if explicit.is_some() {
        return explicit;
    }
    if let Some(sibling) = bundled_sibling_binary() {
        return Some(sibling);
    }
    if cfg!(unix) {
        if let Ok(home) = env::var("HOME") {
            let native = PathBuf::from(home).join(".opencode/bin/opencode");
            if native.is_file() {
                return Some(native);
            }
        }
        if let Some(found) = find_in_path("opencode") {
            return Some(found);
        }
        return None;
    }
    if let Ok(appdata) = env::var("APPDATA") {
        for candidate in ["opencode.exe", "opencode.cmd"] {
            let path = PathBuf::from(&appdata).join("npm").join(candidate);
            if path.is_file() {
                return Some(path);
            }
        }
    }
    if let Some(found) = find_in_path("opencode.exe").or_else(|| find_in_path("opencode.cmd")) {
        return Some(found);
    }
    None
}

/// Resolves the fnscope executable CLI mode runs: a sibling of this executable
/// first (the desktop app and the CLI share one install), then PATH.
pub fn resolve_fnscope_binary() -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "fnscope.exe"
    } else {
        "fnscope"
    };
    if let Ok(exe) = env::current_exe() {
        if let Some(sibling) = exe.parent().map(|dir| dir.join(name)) {
            if sibling.is_file() {
                return Some(sibling);
            }
        }
    }
    find_in_path(name)
}

/// AI-settings status for CLI mode: availability, display path and failure reason.
pub fn fnscope_cli_status() -> (bool, String, Option<String>) {
    match resolve_fnscope_binary() {
        Some(path) => (true, path.to_string_lossy().into_owned(), None),
        None => (
            false,
            String::new(),
            Some("the fnscope CLI was not found next to this executable or on PATH".to_owned()),
        ),
    }
}

/// Executable name for an OpenCode binary on this platform.
fn opencode_exe_name() -> &'static str {
    if cfg!(windows) {
        "opencode.exe"
    } else {
        "opencode"
    }
}

/// Joins one directory ahead of an existing PATH-style value.
fn prepend_path(existing: Option<&std::ffi::OsStr>, dir: &Path) -> Option<std::ffi::OsString> {
    let existing = existing.unwrap_or_default();
    env::join_paths(std::iter::once(dir.to_path_buf()).chain(env::split_paths(existing))).ok()
}

/// Prepends one directory to PATH so shell tool calls find the same fnscope binary.
fn prepend_to_path(dir: &Path) -> Option<std::ffi::OsString> {
    prepend_path(env::var_os("PATH").as_deref(), dir)
}

/// Finds an OpenCode binary shipped next to the running fnscope executable.
fn bundled_sibling_binary() -> Option<PathBuf> {
    let exe = env::current_exe().ok()?;
    let dir = exe.parent()?;
    let candidate = dir.join(opencode_exe_name());
    candidate.is_file().then_some(candidate)
}

/// Per-user engine install directory for the pinned OpenCode version.
pub fn opencode_install_dir(engines_dir: &Path) -> PathBuf {
    engines_dir.join("opencode").join(OPENCODE_PINNED_VERSION)
}

/// Path of the one-click-installed OpenCode executable inside `engines_dir`.
pub fn installed_opencode_path(engines_dir: &Path) -> PathBuf {
    opencode_install_dir(engines_dir).join(opencode_exe_name())
}

/// Searches PATH for one executable file.
fn find_in_path(name: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    for directory in env::split_paths(&path) {
        let candidate = directory.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Saved fnscope AI provider settings projected into OpenCode's config.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpencodeProvider {
    /// OpenAI-compatible base URL from fnscope settings.
    pub base_url: String,
    /// Model name from fnscope settings.
    pub model: String,
    /// Where the model comes from: empty/provider for fnscope's endpoint, `opencode` for native ids.
    pub model_source: String,
    /// API key from fnscope settings (passed via child env, never written to config).
    pub api_key: Option<String>,
}

impl OpencodeProvider {
    /// Splits an OpenCode-native `provider/model` selection, when one is active.
    pub fn native_model(&self) -> Option<(&str, &str)> {
        if self.model_source.trim().eq_ignore_ascii_case("opencode") {
            let (provider, model) = self.model.trim().split_once('/')?;
            if !provider.trim().is_empty() && !model.trim().is_empty() {
                return Some((provider.trim(), model.trim()));
            }
        }
        None
    }
}

/// Kills a child process and its whole tree (Windows cmd shims spawn grandchildren).
fn kill_process_tree(child: &mut Child) {
    if cfg!(windows) {
        let pid = child.id().to_string();
        let mut taskkill = Command::new("taskkill");
        taskkill
            .args(["/PID", &pid, "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        hide_console(&mut taskkill);
        let _ = taskkill.status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// One running OpenCode headless server bound to a project scope.
struct Sidecar {
    base_url: String,
    child: Mutex<Child>,
    log_path: PathBuf,
    /// Per-scope temp directory holding config, logs and trace files.
    directory: PathBuf,
    /// Generated config snapshot; a settings change respawns the sidecar.
    config_json: String,
    /// Tool/agent environment snapshot; a plan or access change respawns so the
    /// CLI shell never reads a stale turn policy.
    turn_env: String,
}

impl Sidecar {
    /// True while the sidecar process has not exited.
    fn is_alive(&self) -> bool {
        self.child
            .lock()
            .map(|mut child| matches!(child.try_wait(), Ok(None)))
            .unwrap_or(false)
    }

    /// Stops the sidecar process tree without touching its temp directory.
    fn terminate(&self) {
        if let Ok(mut child) = self.child.lock() {
            kill_process_tree(&mut child);
        }
    }

    /// Reads the tail of the sidecar's stderr log for diagnostics.
    fn log_tail(&self) -> String {
        fs::read_to_string(&self.log_path)
            .map(|text| {
                let trimmed = text.trim();
                let chars: Vec<char> = trimmed.chars().collect();
                chars[chars.len().saturating_sub(1200)..].iter().collect()
            })
            .unwrap_or_default()
    }
}

impl Drop for Sidecar {
    fn drop(&mut self) {
        self.terminate();
        let _ = fs::remove_dir_all(&self.directory);
    }
}

/// Returns the npm platform package name for the running host.
fn opencode_npm_package() -> Option<String> {
    let package = match (env::consts::OS, env::consts::ARCH) {
        ("windows", "x86_64") => "opencode-windows-x64",
        ("windows", "aarch64") => "opencode-windows-arm64",
        ("linux", "x86_64") => "opencode-linux-x64",
        ("linux", "aarch64") => "opencode-linux-arm64",
        ("macos", "aarch64") => "opencode-darwin-arm64",
        ("macos", "x86_64") => "opencode-darwin-x64",
        _ => return None,
    };
    Some(package.to_owned())
}

/// One-click provisioning source: pinned npm tarball, or `FNSCOPE_OPENCODE_TARBALL` override.
fn opencode_tarball_source(version: &str) -> anyhow::Result<String> {
    if let Ok(override_source) = env::var("FNSCOPE_OPENCODE_TARBALL") {
        let trimmed = override_source.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_owned());
        }
    }
    let package = opencode_npm_package()
        .ok_or_else(|| anyhow::anyhow!("no pinned OpenCode package for this platform"))?;
    Ok(format!(
        "https://registry.npmjs.org/{package}/-/{package}-{version}.tgz"
    ))
}

/// Extracts the OpenCode executable bytes from a gzipped npm tarball.
fn extract_opencode_from_tar_gz(bytes: &[u8]) -> anyhow::Result<Vec<u8>> {
    use flate2::read::GzDecoder;
    let mut tar = Vec::new();
    GzDecoder::new(bytes).read_to_end(&mut tar)?;
    let mut offset = 0usize;
    while offset + 512 <= tar.len() {
        let header = &tar[offset..offset + 512];
        if header.iter().all(|byte| *byte == 0) {
            break;
        }
        let name = String::from_utf8_lossy(&header[..100])
            .trim_matches(|ch| ch == '\0' || ch == ' ')
            .to_owned();
        let prefix = String::from_utf8_lossy(&header[345..500])
            .trim_matches(|ch| ch == '\0' || ch == ' ')
            .to_owned();
        let full_name = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        let size_text = String::from_utf8_lossy(&header[124..136])
            .trim_matches(|ch| ch == '\0' || ch == ' ')
            .to_owned();
        let size = usize::from_str_radix(size_text.trim_start_matches('0'), 8).unwrap_or(0);
        let type_flag = header[156];
        let data_start = offset + 512;
        let data_end = data_start.saturating_add(size).min(tar.len());
        let is_binary =
            full_name.ends_with("bin/opencode") || full_name.ends_with("bin/opencode.exe");
        if (type_flag == b'0' || type_flag == 0) && is_binary && data_end > data_start {
            return Ok(tar[data_start..data_end].to_vec());
        }
        offset = data_start + size.div_ceil(512) * 512;
    }
    anyhow::bail!("OpenCode executable was not found inside the downloaded archive")
}

/// Downloads and installs a pinned OpenCode binary into `engines_dir`.
pub fn install_opencode_into(engines_dir: &Path, version: &str) -> anyhow::Result<PathBuf> {
    let source = opencode_tarball_source(version)?;
    let archive = if source.starts_with("http://") || source.starts_with("https://") {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(180)))
            .http_status_as_error(false)
            .build();
        let agent = ureq::Agent::new_with_config(agent);
        let mut response = agent.get(&source).call().map_err(|error| {
            anyhow::anyhow!("could not download OpenCode from {source}: {error}")
        })?;
        let status = response.status().as_u16();
        if status != 200 {
            anyhow::bail!("OpenCode download failed (HTTP {status}) from {source}");
        }
        let mut bytes = Vec::new();
        response
            .body_mut()
            .as_reader()
            .read_to_end(&mut bytes)
            .map_err(|error| anyhow::anyhow!("could not read OpenCode download: {error}"))?;
        bytes
    } else {
        fs::read(&source)
            .map_err(|error| anyhow::anyhow!("could not read OpenCode archive {source}: {error}"))?
    };
    let binary = extract_opencode_from_tar_gz(&archive)?;
    let directory = opencode_install_dir(engines_dir);
    fs::create_dir_all(&directory)?;
    let target = directory.join(opencode_exe_name());
    let partial = directory.join(".opencode.part");
    fs::write(&partial, &binary)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(&partial)?.permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&partial, permissions)?;
    }
    fs::rename(&partial, &target)?;
    Ok(target)
}

/// One-click installer entry point for the pinned OpenCode release.
pub fn install_opencode(engines_dir: &Path) -> anyhow::Result<PathBuf> {
    install_opencode_into(engines_dir, OPENCODE_PINNED_VERSION)
}

/// Runtime snapshot exposed to health and AI settings so the UI can show the truth.
#[derive(Clone, Debug)]
pub struct OpencodeStatus {
    /// Effective runtime: `opencode` or `builtin`.
    pub runtime: String,
    /// Saved preference: `auto`, `opencode` or `builtin`.
    pub preference: String,
    /// True when an OpenCode binary was discovered.
    pub available: bool,
    /// True when `FNSCOPE_AGENT_RUNTIME` forced the choice.
    pub env_forced: bool,
    /// Display path of the discovered binary.
    pub binary: String,
    /// Why OpenCode is unavailable, when it is.
    pub reason: Option<String>,
}

/// Process-wide sidecar pool keyed by project scope id.
pub struct OpencodeManager {
    settings: OpencodeSettings,
    preference: Mutex<String>,
    /// Saved tool mode; the env override in `settings` wins when present.
    tool_mode: Mutex<String>,
    sidecars: Mutex<HashMap<String, Arc<Sidecar>>>,
    active_traces: Mutex<HashMap<String, Arc<Tracer>>>,
    /// Binary installed by the one-click installer or loaded from the engines dir.
    installed_binary: Mutex<Option<PathBuf>>,
    /// Per-user engines directory scanned for an installed OpenCode binary.
    engine_dir: Mutex<Option<PathBuf>>,
    /// Last `/provider` catalog fetched from a live sidecar (models + variants).
    provider_catalog: Mutex<Option<Value>>,
    /// Cached `opencode models --verbose` catalog and the instant it was fetched.
    cli_catalog: Mutex<Option<(Instant, Vec<crate::agent::curated::ModelOption>)>>,
}

impl OpencodeManager {
    /// Builds a manager from the current process environment.
    pub fn from_env() -> Self {
        Self {
            settings: OpencodeSettings::from_env(),
            preference: Mutex::new("auto".to_owned()),
            tool_mode: Mutex::new(crate::ai_settings::DEFAULT_TOOL_MODE.to_owned()),
            sidecars: Mutex::new(HashMap::new()),
            active_traces: Mutex::new(HashMap::new()),
            installed_binary: Mutex::new(None),
            engine_dir: Mutex::new(None),
            provider_catalog: Mutex::new(None),
            cli_catalog: Mutex::new(None),
        }
    }

    /// Registers the per-user engines directory and adopts an installed binary there.
    pub fn set_engine_dir(&self, engines_dir: &Path) {
        *self
            .engine_dir
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(engines_dir.to_path_buf());
        let installed = installed_opencode_path(engines_dir);
        if installed.is_file() {
            self.register_binary(installed);
        }
    }

    /// Registers an installed/bundled binary so status and turns use it immediately.
    pub fn register_binary(&self, path: PathBuf) {
        *self
            .installed_binary
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(path);
        *self
            .cli_catalog
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    }

    /// True when some usable OpenCode binary (registered or discovered) exists.
    pub fn binary_available(&self) -> bool {
        self.installed_binary
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_some()
            || self.settings.available
    }

    /// Display path of the active OpenCode binary.
    pub fn binary_display(&self) -> String {
        if let Some(path) = self
            .installed_binary
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
        {
            return path.to_string_lossy().into_owned();
        }
        self.settings.opencode_bin.to_string_lossy().into_owned()
    }

    /// Resolved binary path for spawning a sidecar.
    fn binary_path(&self) -> anyhow::Result<PathBuf> {
        if let Some(path) = self
            .installed_binary
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .cloned()
        {
            return Ok(path);
        }
        if self.settings.available {
            return Ok(self.settings.opencode_bin.clone());
        }
        anyhow::bail!("OpenCode binary was not found; install OpenCode or set {OPENCODE_BIN_ENV}")
    }

    /// Returns the tracer of the live OpenCode turn for one project scope, if any.
    pub fn active_tracer(&self, project_scope_id: &str) -> Option<Arc<Tracer>> {
        self.active_traces
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(project_scope_id)
            .cloned()
    }

    /// Registers the tracer MCP bridge calls should append to for this turn.
    fn set_active_tracer(&self, project_scope_id: &str, tracer: Arc<Tracer>) {
        self.active_traces
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(project_scope_id.to_owned(), tracer);
    }

    /// Removes the active tracer once a turn has finished.
    fn clear_active_tracer(&self, project_scope_id: &str) {
        self.active_traces
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(project_scope_id);
    }

    /// Applies the saved AI-settings runtime preference (`auto`, `opencode`, `builtin`).
    pub fn apply_preference(&self, preference: &str) {
        *self
            .preference
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = normalize_preference(preference);
    }

    /// Applies the saved tool mode (`mcp`, `cli`, `both` or `code`) for the next turn.
    pub fn apply_tool_mode(&self, tool_mode: &str) {
        *self
            .tool_mode
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) =
            crate::ai_settings::normalize_tool_mode(tool_mode);
    }

    /// Effective tool mode: the `FNSCOPE_OPENCODE_TOOL_MODE` override wins over the saved value.
    pub fn tool_mode(&self) -> String {
        self.settings.tool_mode.clone().unwrap_or_else(|| {
            self.tool_mode
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone()
        })
    }

    /// The valid environment override, when one is set.
    pub fn tool_mode_env_override(&self) -> Option<String> {
        self.settings.tool_mode.clone()
    }

    /// The `provider/model` forced by `FNSCOPE_OPENCODE_MODEL`, when one is set.
    pub fn model_env_override(&self) -> Option<String> {
        self.settings
            .model
            .as_ref()
            .map(|(provider, model)| format!("{provider}/{model}"))
    }

    /// Current saved preference.
    fn preference_value(&self) -> String {
        self.preference
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Effective runtime: explicit env wins, then saved preference, then auto-detect.
    pub fn effective_runtime(&self) -> &'static str {
        match self.settings.env_override {
            Some(true) => "opencode",
            Some(false) => "builtin",
            None => {
                if self.preference_value() == "builtin" {
                    "builtin"
                } else if self.binary_available() {
                    "opencode"
                } else {
                    "builtin"
                }
            }
        }
    }

    /// True when the OpenCode runtime is active for the next assistant turn.
    pub fn enabled(&self) -> bool {
        self.effective_runtime() == "opencode"
    }

    /// Returns the browser-safe runtime status.
    pub fn status(&self) -> OpencodeStatus {
        let preference = self.preference_value();
        let runtime = self.effective_runtime().to_owned();
        let available = self.binary_available();
        let reason = if !available {
            Some(
                "OpenCode binary was not found; install OpenCode or set FNSCOPE_OPENCODE_BIN"
                    .to_owned(),
            )
        } else if self.settings.env_override.is_some() {
            Some(format!("runtime forced by {RUNTIME_ENV}"))
        } else {
            None
        };
        OpencodeStatus {
            runtime,
            preference,
            available,
            env_forced: self.settings.env_override.is_some(),
            binary: self.binary_display(),
            reason,
        }
    }

    /// Returns the last cached OpenCode `/provider` catalog, when a sidecar has answered.
    pub fn provider_catalog(&self) -> Option<Value> {
        self.provider_catalog
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Stores the latest `/provider` catalog fetched from a live sidecar.
    fn set_provider_catalog(&self, value: Value) {
        *self
            .provider_catalog
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(value);
    }

    /// Returns the installed CLI model catalog, cached for 60 seconds.
    pub fn catalog_models(&self) -> Vec<crate::agent::curated::ModelOption> {
        const TTL: Duration = Duration::from_secs(60);
        if let Some((at, cached)) = self
            .cli_catalog
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
        {
            if at.elapsed() < TTL {
                return cached.clone();
            }
        }
        let Ok(binary) = self.binary_path() else {
            return Vec::new();
        };
        let models = crate::agent::curated::run_opencode_models(&binary);
        if !models.is_empty() {
            *self
                .cli_catalog
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) =
                Some((Instant::now(), models.clone()));
        }
        models
    }

    /// Returns the live sidecar for a project scope, spawning it on first use.
    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    fn ensure_sidecar(
        &self,
        sidecar_key: &str,
        project_scope_id: &str,
        root: &Path,
        mcp_base_url: &str,
        provider: Option<&OpencodeProvider>,
        tool_mode: &str,
        turn_mode: &str,
        access: &str,
        store_path: Option<&Path>,
        watcher: Option<(&str, &[String])>,
    ) -> anyhow::Result<Arc<Sidecar>> {
        let binary = self.binary_path()?;
        let config_json = match watcher {
            Some((watcher_id, allowed_tools)) => opencode_watcher_config_json(
                project_scope_id,
                mcp_base_url,
                provider,
                tool_mode,
                allowed_tools,
                watcher_id,
            ),
            None => opencode_config_json(project_scope_id, mcp_base_url, provider, tool_mode),
        };
        let mut sidecars = self
            .sidecars
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let tracer = self.active_tracer(sidecar_key);
        let env_key = turn_env(tool_mode, turn_mode, access, store_path);
        if let Some(sidecar) = sidecars.get(sidecar_key) {
            if sidecar.is_alive()
                && sidecar.config_json == config_json
                && sidecar.turn_env == env_key
            {
                if let Some(tracer) = tracer.as_deref() {
                    tracer.record(
                        "sidecar.reuse",
                        format!("reusing sidecar at {}", sidecar.base_url),
                        None,
                    );
                }
                return Ok(Arc::clone(sidecar));
            }
            if let Some(tracer) = tracer.as_deref() {
                let reason = if sidecar.is_alive() {
                    "provider/runtime settings changed; respawning"
                } else {
                    "tracked sidecar exited; respawning"
                };
                tracer.record(
                    "sidecar.replace",
                    reason,
                    Some(json!({
                        "baseUrl": sidecar.base_url,
                        "logTail": clip_text(&sidecar.log_tail(), 1200),
                    })),
                );
            }
            sidecars.remove(sidecar_key);
        }
        let spawned = spawn_sidecar(
            &binary,
            sidecar_key,
            project_scope_id,
            root,
            mcp_base_url,
            provider,
            &config_json,
            tool_mode,
            turn_mode,
            access,
            store_path,
            tracer.as_deref(),
        )?;
        let sidecar = Arc::new(spawned);
        sidecars.insert(sidecar_key.to_owned(), Arc::clone(&sidecar));
        Ok(sidecar)
    }

    /// Kills one project's sidecar, removes its temp directory and clears active turn state.
    pub fn cleanup_project(&self, project_scope_id: &str) -> bool {
        let removed = self
            .sidecars
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(project_scope_id);
        let had_sidecar = removed.is_some();
        if let Some(sidecar) = removed {
            sidecar.terminate();
        }
        self.clear_active_tracer(project_scope_id);
        let directory = env::temp_dir()
            .join(SIDECAR_TEMP_DIR)
            .join(sanitize_component(project_scope_id));
        let _ = fs::remove_dir_all(directory);
        had_sidecar
    }

    /// Stops every sidecar process and removes their temp directories (server shutdown).
    pub fn shutdown_all(&self) {
        let sidecars: Vec<Arc<Sidecar>> = {
            let mut map = self
                .sidecars
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            map.drain().map(|(_, sidecar)| sidecar).collect()
        };
        for sidecar in &sidecars {
            sidecar.terminate();
        }
        self.active_traces
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
        // Drop closes processes and removes each sidecar's directory.
        drop(sidecars);
        let root = env::temp_dir().join(SIDECAR_TEMP_DIR);
        if let Ok(entries) = fs::read_dir(&root) {
            for entry in entries.flatten() {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
}

/// Removes stale per-scope OpenCode temp directories older than `max_age`.
pub fn prune_stale(max_age: Duration) -> usize {
    prune_stale_in(&env::temp_dir().join(SIDECAR_TEMP_DIR), max_age)
}

/// Testable variant of [`prune_stale`] rooted at an explicit temp directory.
pub fn prune_stale_in(root: &Path, max_age: Duration) -> usize {
    let mut removed = 0usize;
    let Ok(entries) = fs::read_dir(root) else {
        return 0;
    };
    let now = std::time::SystemTime::now();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let modified = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .unwrap_or(now);
        let age = now.duration_since(modified).unwrap_or_default();
        if age >= max_age && fs::remove_dir_all(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Inputs for one assistant turn handled by OpenCode.
pub struct OpencodeTurnInput {
    /// Shared store for events, messages and session mapping.
    pub store: Arc<Store>,
    /// fnscope assistant session id (one OpenCode session per conversation).
    pub session_id: String,
    /// Assistant message seq, also the `s<N>` scope id.
    pub assistant_seq: i64,
    /// Project scope id used by the MCP endpoint.
    pub project_scope_id: String,
    /// Local fnscope server base URL hosting the remote MCP endpoint.
    pub mcp_base_url: String,
    /// Project root used as OpenCode's working directory.
    pub root: PathBuf,
    /// `plan` or `build`.
    pub mode: String,
    /// Access level: `full` or `limited`.
    pub access: String,
    /// User question, stored separately from hidden context.
    pub question: String,
    /// Rendered project context plus hidden focus/reply tail.
    pub context: String,
    /// Saved fnscope AI provider settings projected into OpenCode.
    pub provider: Option<OpencodeProvider>,
    /// Optional reasoning/thinking variant selected in AI settings.
    pub thinking: Option<String>,
    /// Watcher id for an isolated read-only watcher turn; `None` for the main session.
    pub watcher_id: Option<String>,
    /// Watcher allowlist limiting the fnscope tools available to this turn.
    pub allowed_tools: Vec<String>,
    /// Hard read-only flag for watcher turns; enforced by both config and MCP policy.
    pub read_only: bool,
    /// Cooperative stop flag shared with the server run registry.
    pub cancel: CancelToken,
    /// Coordinator that syncs external edits into SQLite before invalidation.
    pub(crate) rescan: Arc<RescanCoordinator>,
    /// True when an interrupted turn was re-opened and connection errors should retry.
    pub retry_on_transport_failure: bool,
}

/// Sanitizes one path component for a temp config directory.
fn sanitize_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for character in value.chars() {
        if character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.') {
            out.push(character);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        out.push('_');
    }
    out
}

/// Plain-text mirror of the trace rows for live tailing beside the sidecar log.
fn trace_log_path(project_scope_id: &str) -> PathBuf {
    env::temp_dir()
        .join("fnscope-opencode")
        .join(sanitize_component(project_scope_id))
        .join("fnscope-trace.log")
}

/// Picks a free loopback port for a new sidecar process.
fn free_port() -> anyhow::Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    Ok(listener.local_addr()?.port())
}

/// OpenCode permission rules: read-only tools stay allowed, mutating/risky tools ask.
///
/// The driver answers each ask through fnscope's own `ServerPermission` policy
/// (`full`/`limited`/`plan`), so OpenCode never gets blanket `allow` for mutations.
fn opencode_permission_config(tool_mode: &str) -> Value {
    let mut rules = serde_json::Map::new();
    rules.insert("*".to_owned(), json!("allow"));
    for native in ["bash", "edit", "write", "patch", "webfetch", "task"] {
        let deny = native == "bash" && tool_mode != "cli";
        rules.insert(native.to_owned(), json!(if deny { "deny" } else { "ask" }));
    }
    // One ask per mutating fnscope tool, derived from the catalog so a new
    // mutating tool can never silently fall back to `*: allow`.
    for spec in crate::agent::catalog::tools() {
        if crate::agent::catalog::is_mutating(&spec.name) {
            rules.insert(
                format!("fnscope_{}", spec.name.replace('.', "_")),
                json!("ask"),
            );
        }
    }
    Value::Object(rules)
}

/// OpenCode permission rules for an isolated watcher sidecar.
///
/// The main session starts `*: allow` and asks on every mutating tool. A
/// watcher sidecar is deny-by-default: only read-only native tools and the
/// watcher's own non-mutating fnscope allowlist are allowed, so bypassing the
/// MCP policy still cannot edit or run a shell.
fn opencode_watcher_permission_config(tool_mode: &str, allowed_tools: &[String]) -> Value {
    let mut rules = serde_json::Map::new();
    rules.insert("*".to_owned(), json!("deny"));
    for native in ["read", "glob", "grep", "list", "ls"] {
        rules.insert(native.to_owned(), json!("allow"));
    }
    for native in [
        "bash",
        "edit",
        "write",
        "patch",
        "webfetch",
        "task",
        "todowrite",
    ] {
        rules.insert(native.to_owned(), json!("deny"));
    }
    if tool_mode == "code" {
        // Code Mode's nested calls are still bounded by the MCP watcher policy.
        rules.insert("fnscope_code_run".to_owned(), json!("allow"));
    } else {
        for tool in allowed_tools {
            let trimmed = tool.trim();
            if trimmed.is_empty() || trimmed == "__watcher_no_tools__" {
                continue;
            }
            if tool_is_mutating(trimmed, &Value::Null) {
                continue;
            }
            let normalized = trimmed
                .strip_prefix("fnscope_")
                .unwrap_or(trimmed)
                .replace('.', "_");
            rules.insert(format!("fnscope_{normalized}"), json!("allow"));
        }
    }
    Value::Object(rules)
}

/// Builds the generated per-scope OpenCode config JSON.
///
/// CLI mode omits `mcp.fnscope` entirely so no fnscope tool schema is advertised
/// and no MCP server starts; MCP, Both and Code Mode keep the bridge enabled
/// (Code Mode narrows what that endpoint advertises, not whether it exists).
fn opencode_config_value(
    project_scope_id: &str,
    mcp_base_url: &str,
    provider: Option<&OpencodeProvider>,
    tool_mode: &str,
) -> Value {
    opencode_config_with(
        project_scope_id,
        mcp_base_url,
        provider,
        tool_mode,
        opencode_permission_config(tool_mode),
        None,
    )
}

/// Builds the isolated deny-by-default config for one watcher sidecar.
fn opencode_watcher_config_value(
    project_scope_id: &str,
    mcp_base_url: &str,
    provider: Option<&OpencodeProvider>,
    tool_mode: &str,
    allowed_tools: &[String],
    watcher_id: &str,
) -> Value {
    opencode_config_with(
        project_scope_id,
        mcp_base_url,
        provider,
        tool_mode,
        opencode_watcher_permission_config(tool_mode, allowed_tools),
        Some(watcher_id),
    )
}

/// Shared builder for main and watcher OpenCode configs.
fn opencode_config_with(
    project_scope_id: &str,
    mcp_base_url: &str,
    provider: Option<&OpencodeProvider>,
    tool_mode: &str,
    permission: Value,
    watcher_id: Option<&str>,
) -> Value {
    let mut mcp_url = format!(
        "{}/api/scopes/{}/agent/mcp",
        mcp_base_url.trim_end_matches('/'),
        project_scope_id
    );
    if let Some(watcher_id) = watcher_id {
        mcp_url.push_str("?watcher=");
        mcp_url.push_str(watcher_id.trim());
    }
    let mut config = json!({
        "$schema": "https://opencode.ai/config.json",
        "permission": permission,
    });
    if tool_mode != "cli" {
        config["mcp"] = json!({
            "fnscope": {
                "type": "remote",
                "url": mcp_url,
                "enabled": true
            }
        });
    }
    if let Some(provider) = provider.filter(|provider| {
        provider.native_model().is_none()
            && !provider.base_url.trim().is_empty()
            && !provider.model.trim().is_empty()
    }) {
        let mut options = json!({ "baseURL": provider.base_url.trim() });
        if provider
            .api_key
            .as_deref()
            .is_some_and(|key| !key.trim().is_empty())
        {
            // The key is substituted from child env at load time; it never lands in the temp file.
            options["apiKey"] = json!("{env:FNSCOPE_OPENCODE_API_KEY}");
        }
        let model = provider.model.trim();
        config["provider"] = json!({
            "fnscope": {
                "name": "fnscope AI settings",
                "npm": "@ai-sdk/openai-compatible",
                "options": options,
                "models": { model: { "name": model } }
            }
        });
        config["model"] = json!(format!("fnscope/{model}"));
    }
    config
}

/// Serializes the generated per-scope OpenCode config with the fnscope MCP endpoint attached.
fn opencode_config_json(
    project_scope_id: &str,
    mcp_base_url: &str,
    provider: Option<&OpencodeProvider>,
    tool_mode: &str,
) -> String {
    serde_json::to_string_pretty(&opencode_config_value(
        project_scope_id,
        mcp_base_url,
        provider,
        tool_mode,
    ))
    .unwrap_or_else(|_| "{}".to_owned())
}

/// Serializes the isolated watcher OpenCode config with its scoped MCP URL attached.
fn opencode_watcher_config_json(
    project_scope_id: &str,
    mcp_base_url: &str,
    provider: Option<&OpencodeProvider>,
    tool_mode: &str,
    allowed_tools: &[String],
    watcher_id: &str,
) -> String {
    serde_json::to_string_pretty(&opencode_watcher_config_value(
        project_scope_id,
        mcp_base_url,
        provider,
        tool_mode,
        allowed_tools,
        watcher_id,
    ))
    .unwrap_or_else(|_| "{}".to_owned())
}

/// Builds the command line for one sidecar process, handling `.cmd` shims on Windows.
fn sidecar_command(bin: &Path, port: u16) -> Command {
    let mut command = if cfg!(windows)
        && bin
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("cmd"))
    {
        let mut command = Command::new("cmd");
        command.arg("/C").arg(bin);
        command
    } else {
        Command::new(bin)
    };
    command.args([
        "serve",
        "--hostname",
        "127.0.0.1",
        "--port",
        &port.to_string(),
    ]);
    hide_console(&mut command);
    command
}

/// Spawns one OpenCode server and waits until its health endpoint answers.
#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]
fn spawn_sidecar(
    binary: &Path,
    sidecar_key: &str,
    project_scope_id: &str,
    root: &Path,
    mcp_base_url: &str,
    provider: Option<&OpencodeProvider>,
    config_json: &str,
    tool_mode: &str,
    turn_mode: &str,
    access: &str,
    store_path: Option<&Path>,
    tracer: Option<&Tracer>,
) -> anyhow::Result<Sidecar> {
    let port = free_port()?;
    let directory = env::temp_dir()
        .join(SIDECAR_TEMP_DIR)
        .join(sanitize_component(sidecar_key));
    fs::create_dir_all(&directory)?;
    let config_path = directory.join("opencode.json");
    let log_path = directory.join("opencode.log");
    fs::write(&config_path, config_json)?;
    let base_url = format!("http://127.0.0.1:{port}");
    let log = File::create(&log_path)?;
    let spawn_started = Instant::now();
    let mut command = sidecar_command(binary, port);
    command
        .current_dir(root)
        .env("OPENCODE_CONFIG", &config_path)
        .env("OPENCODE_DISABLE_AUTOUPDATE", "1")
        .env_remove("OPENCODE_CONFIG_CONTENT");
    if !matches!(tool_mode, "mcp" | "code") {
        // The CLI shell needs the same binary, database, project and turn policy as the UI.
        for (key, value) in sidecar_cli_env(
            tool_mode,
            turn_mode,
            access,
            project_scope_id,
            mcp_base_url,
            store_path,
        ) {
            command.env(key, value);
        }
        if let Some(dir) =
            resolve_fnscope_binary().and_then(|binary| binary.parent().map(Path::to_path_buf))
        {
            if let Some(path) = prepend_to_path(&dir) {
                command.env("PATH", path);
            }
        }
    }
    if let Some(key) = provider
        .and_then(|provider| provider.api_key.as_deref())
        .map(str::trim)
        .filter(|key| !key.is_empty())
    {
        command.env("FNSCOPE_OPENCODE_API_KEY", key);
    } else {
        command.env_remove("FNSCOPE_OPENCODE_API_KEY");
    }
    let child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(log))
        .spawn()
        .map_err(|error| {
            if let Some(tracer) = tracer {
                tracer.record(
                    "sidecar.spawn_failed",
                    format!("could not start `{}`: {error}", binary.display()),
                    Some(json!({ "bin": binary.display().to_string() })),
                );
            }
            anyhow::anyhow!(
                "could not start OpenCode sidecar `{}`: {error}",
                binary.display()
            )
        })?;
    let mut child = child;
    if let Some(tracer) = tracer {
        tracer.record(
            "sidecar.spawn",
            format!("spawned pid {} on {base_url}", child.id()),
            Some(json!({
                "bin": binary.display().to_string(),
                "root": root.to_string_lossy(),
                "configPath": config_path.to_string_lossy(),
                "logPath": log_path.to_string_lossy(),
                "baseUrl": base_url,
                "mcpBaseUrl": mcp_base_url,
            })),
        );
    }
    let health_agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(1)))
        .http_status_as_error(false)
        .build();
    let health_agent = ureq::Agent::new_with_config(health_agent);
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut healthy = false;
    let mut attempts = 0u32;
    let mut last_probe = String::new();
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(status)) => {
                let tail = fs::read_to_string(&log_path).unwrap_or_default();
                if let Some(tracer) = tracer {
                    tracer.record(
                        "sidecar.spawn_failed",
                        format!("sidecar exited during startup ({status})"),
                        Some(json!({ "logTail": clip_text(&tail, 2000), "baseUrl": base_url })),
                    );
                }
                anyhow::bail!(
                    "OpenCode sidecar exited during startup ({status}): {}",
                    tail.trim()
                );
            }
            Ok(None) => {}
            Err(error) => anyhow::bail!("OpenCode sidecar wait failed: {error}"),
        }
        attempts += 1;
        let url = format!("{base_url}/global/health");
        match health_agent.get(&url).call() {
            Ok(mut response) => {
                let status = response.status().as_u16();
                let body = response.body_mut().read_to_string().unwrap_or_default();
                if status == 200
                    && serde_json::from_str::<Value>(&body)
                        .ok()
                        .and_then(|value| value.get("healthy").and_then(Value::as_bool))
                        == Some(true)
                {
                    healthy = true;
                    break;
                }
                last_probe = format!("HTTP {status}: {}", clip_text(&body, 200));
            }
            Err(error) => last_probe = error.to_string(),
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    if !healthy {
        let _ = child.kill();
        let _ = child.wait();
        let tail = fs::read_to_string(&log_path).unwrap_or_default();
        let _ = fs::remove_file(&config_path);
        if let Some(tracer) = tracer {
            tracer.record(
                "sidecar.spawn_failed",
                format!("sidecar did not become healthy at {base_url}"),
                Some(json!({
                    "attempts": attempts,
                    "lastProbe": last_probe,
                    "logTail": clip_text(&tail, 2000),
                })),
            );
        }
        anyhow::bail!(
            "OpenCode sidecar did not become healthy at {base_url}: {}",
            tail.trim()
        );
    }
    if let Some(tracer) = tracer {
        tracer.record(
            "sidecar.healthy",
            format!("healthy after {}ms", spawn_started.elapsed().as_millis()),
            Some(json!({ "attempts": attempts, "baseUrl": base_url })),
        );
    }
    Ok(Sidecar {
        base_url,
        child: Mutex::new(child),
        log_path,
        directory,
        config_json: config_json.to_owned(),
        turn_env: turn_env(tool_mode, turn_mode, access, store_path),
    })
}

/// Scoping variables handed to a CLI-capable sidecar; empty for MCP-only turns.
fn sidecar_cli_env(
    tool_mode: &str,
    turn_mode: &str,
    access: &str,
    project_scope_id: &str,
    mcp_base_url: &str,
    store_path: Option<&Path>,
) -> Vec<(&'static str, String)> {
    // Code Mode reaches the project through the MCP endpoint, exactly like MCP.
    if matches!(tool_mode, "mcp" | "code") {
        return Vec::new();
    }
    let mut vars = vec![
        ("FNSCOPE_TOOL_MODE", tool_mode.to_owned()),
        ("FNSCOPE_TURN_MODE", turn_mode.to_owned()),
        ("FNSCOPE_ACCESS", access.to_owned()),
        // Bare scope id: the CLI resolves it to the project root through the
        // store (FNSCOPE_DB), and tool commands use it as the scope directly.
        ("FNSCOPE_SCOPE", project_scope_id.to_owned()),
        ("FNSCOPE_SERVER_URL", mcp_base_url.to_owned()),
    ];
    if let Some(path) = store_path {
        vars.push(("FNSCOPE_DB", path.display().to_string()));
    }
    vars
}

/// Snapshot of the CLI-facing env so a turn-policy change respawns the sidecar.
///
/// MCP-only turns (including Code Mode) do not set these variables, so their
/// snapshot is empty and plan/build toggles never restart the MCP sidecar.
fn turn_env(tool_mode: &str, turn_mode: &str, access: &str, store_path: Option<&Path>) -> String {
    if matches!(tool_mode, "mcp" | "code") {
        return String::new();
    }
    format!(
        "{tool_mode}|{turn_mode}|{access}|{}",
        store_path
            .map(|path| path.display().to_string())
            .unwrap_or_default()
    )
}

/// Small blocking HTTP client for one OpenCode sidecar.
struct OpenCodeClient {
    base_url: String,
    agent: ureq::Agent,
}

impl OpenCodeClient {
    fn new(base_url: String) -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .http_status_as_error(false)
            .build();
        Self {
            base_url,
            agent: ureq::Agent::new_with_config(config),
        }
    }
    fn get_json(&self, path: &str) -> anyhow::Result<(u16, Value)> {
        let url = format!("{}{path}", self.base_url);
        let mut response = self
            .agent
            .get(&url)
            .call()
            .map_err(|error| sidecar_unavailable(format!("GET {url} failed: {error}")))?;
        let status = response.status().as_u16();
        let body = response.body_mut().read_to_string().unwrap_or_default();
        let value = serde_json::from_str(&body).unwrap_or_else(|_| json!({ "text": body }));
        Ok((status, value))
    }
    fn post_json(&self, path: &str, body: &Value) -> anyhow::Result<(u16, Value)> {
        let url = format!("{}{path}", self.base_url);
        let mut response = self
            .agent
            .post(&url)
            .header("Content-Type", "application/json")
            .send_json(body)
            .map_err(|error| sidecar_unavailable(format!("POST {url} failed: {error}")))?;
        let status = response.status().as_u16();
        let body_text = response.body_mut().read_to_string().unwrap_or_default();
        let value =
            serde_json::from_str(&body_text).unwrap_or_else(|_| json!({ "text": body_text }));
        Ok((status, value))
    }
    fn post_empty(&self, path: &str) -> anyhow::Result<u16> {
        let url = format!("{}{path}", self.base_url);
        let mut response = self
            .agent
            .post(&url)
            .send_empty()
            .map_err(|error| sidecar_unavailable(format!("POST {url} failed: {error}")))?;
        let _ = response.body_mut().read_to_string();
        Ok(response.status().as_u16())
    }
    fn messages(&self, session_id: &str) -> anyhow::Result<Vec<Value>> {
        let (status, value) = self.get_json(&format!("/session/{session_id}/message"))?;
        if status != 200 {
            anyhow::bail!("OpenCode message list failed (HTTP {status}): {value}");
        }
        Ok(value.as_array().cloned().unwrap_or_default())
    }
    fn message_ids(&self, session_id: &str) -> anyhow::Result<HashSet<String>> {
        Ok(self
            .messages(session_id)?
            .iter()
            .filter_map(|message| {
                message
                    .pointer("/info/id")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .collect())
    }
    fn session_busy(&self, session_id: &str) -> anyhow::Result<bool> {
        let (status, value) = self.get_json("/session/status")?;
        if status != 200 {
            return Ok(false);
        }
        let busy = value
            .get(session_id)
            .and_then(|entry| entry.get("type").or_else(|| entry.get("status")))
            .and_then(Value::as_str)
            == Some("busy");
        Ok(busy)
    }
    fn todos(&self, session_id: &str) -> anyhow::Result<Vec<Value>> {
        let (status, value) = self.get_json(&format!("/session/{session_id}/todo"))?;
        if status != 200 {
            anyhow::bail!("OpenCode todo list failed (HTTP {status}): {value}");
        }
        if let Some(items) = value.as_array() {
            return Ok(items.clone());
        }
        Ok(value
            .get("todos")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default())
    }
    fn abort(&self, session_id: &str) -> anyhow::Result<()> {
        let status = self.post_empty(&format!("/session/{session_id}/abort"))?;
        if status >= 400 {
            anyhow::bail!("OpenCode abort failed (HTTP {status})");
        }
        Ok(())
    }
}

/// Engine key that isolates OpenCode sessions per tool interface.
///
/// MCP keeps the historical `opencode` key so existing sessions are reused
/// unchanged; CLI and Both get their own key so they never inherit MCP tool
/// history (and switching back restores the MCP session).
fn opencode_engine_id(tool_mode: &str) -> &'static str {
    match tool_mode {
        "cli" => "opencode-cli",
        "both" => "opencode-both",
        // Code Mode advertises a different tool surface on the same URL, so it
        // must not inherit the full MCP catalog's conversation history.
        "code" => "opencode-code",
        _ => "opencode",
    }
}

/// Map key isolating one watcher's OpenCode sidecar and tracer from the main session.
pub fn watcher_scope_key(project_scope_id: &str, watcher_id: &str) -> String {
    format!("{}#watcher:{}", project_scope_id.trim(), watcher_id.trim())
}

/// Loads the durable OpenCode session for this conversation or creates one.
fn ensure_session(
    client: &OpenCodeClient,
    store: &Store,
    assistant_session_id: &str,
    title: &str,
    directory: &Path,
    engine_id: &str,
    tracer: Option<&Tracer>,
) -> anyhow::Result<String> {
    if let Some(existing) = store.engine_session_id(engine_id, assistant_session_id)? {
        let (status, _) = client.get_json(&format!("/session/{existing}"))?;
        if status == 200 {
            if let Some(tracer) = tracer {
                tracer.record(
                    "session.reuse",
                    format!("reusing OpenCode session {existing}"),
                    Some(json!({ "opencodeSessionId": existing })),
                );
            }
            return Ok(existing);
        }
        if let Some(tracer) = tracer {
            tracer.record(
                "session.recreate",
                format!("mapped session {existing} returned HTTP {status}; creating a replacement"),
                None,
            );
        }
    }
    let (status, body) = client.post_json("/session", &json!({ "title": title }))?;
    if status != 200 {
        if let Some(tracer) = tracer {
            tracer.record(
                "session.create_failed",
                format!("OpenCode session create failed (HTTP {status})"),
                Some(json!({ "body": clip_text(&body.to_string(), 600) })),
            );
        }
        anyhow::bail!("OpenCode session create failed (HTTP {status}): {body}");
    }
    let id = body
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.trim().is_empty())
        .ok_or_else(|| anyhow::anyhow!("OpenCode session response had no id: {body}"))?
        .to_owned();
    store.set_engine_session(
        engine_id,
        assistant_session_id,
        &id,
        &directory.to_string_lossy(),
    )?;
    if let Some(tracer) = tracer {
        tracer.record(
            "session.create",
            format!("created OpenCode session {id}"),
            Some(json!({
                "opencodeSessionId": id,
                "assistantSessionId": assistant_session_id,
                "engineId": engine_id,
                "directory": directory.to_string_lossy(),
                "title": title,
            })),
        );
    }
    Ok(id)
}

/// Persists then broadcasts one controller-shaped event for this scope.
struct Emitter {
    store: Arc<Store>,
    session_id: String,
    scope_id: String,
    tracer: Option<Arc<Tracer>>,
    error: Option<String>,
    wrote: bool,
}

impl Emitter {
    #[cfg(test)]
    fn new(store: Arc<Store>, session_id: String, scope_id: String) -> Self {
        Self::with_tracer(store, session_id, scope_id, None)
    }
    fn with_tracer(
        store: Arc<Store>,
        session_id: String,
        scope_id: String,
        tracer: Option<Arc<Tracer>>,
    ) -> Self {
        Self {
            store,
            session_id,
            scope_id,
            tracer,
            error: None,
            wrote: false,
        }
    }
    fn trace(&self, stage: &str, message: impl Into<String>, data: Option<Value>) {
        if let Some(tracer) = self.tracer.as_deref() {
            tracer.record(stage, message, data);
        }
    }
    fn emit(&mut self, event: AgentEvent) {
        if matches!(event, AgentEvent::WorkspaceInvalidated { .. }) {
            self.wrote = true;
        }
        let kind = event.kind();
        let call_id = event.call_id().map(str::to_owned);
        let payload = event.payload().to_string();
        match self.store.append_agent_event(
            &self.session_id,
            &self.scope_id,
            kind,
            call_id.as_deref(),
            &payload,
        ) {
            Ok(stored) => {
                self.trace(
                    "event",
                    format!("{} seq={}", stored.kind, stored.seq),
                    Some(json!({
                        "kind": stored.kind,
                        "seq": stored.seq,
                        "callId": stored.call_id,
                    })),
                );
                stream::publish(&self.session_id, &stored)
            }
            Err(error) => {
                self.trace(
                    "event.persist_failed",
                    format!("{kind}: {error}"),
                    Some(json!({ "kind": kind, "callId": call_id })),
                );
                if self.error.is_none() {
                    self.error = Some(error.to_string());
                }
            }
        }
    }
}

/// Tool name without OpenCode's MCP server prefix (`fnscope_`).
fn tool_suffix(tool: &str) -> &str {
    tool.strip_prefix("fnscope_").unwrap_or(tool)
}

/// Maps a prefixed or MCP-underscored tool back to the canonical fnscope catalog name.
///
/// `tool_suffix` and this helper only see OpenCode event strings, while the shared
/// `tool_names::resolve_tool_name` resolver needs the registry's known names, so the
/// static namespace table stays here. Registry-backed dispatch and `tools.discover`
/// use the resolver instead.
pub(super) fn canonical_tool_name(tool: &str) -> String {
    let rest = tool.strip_prefix("fnscope_").unwrap_or(tool);
    for (prefix, namespace) in [
        ("workspace_", "workspace"),
        ("blueprint_", "blueprint"),
        ("terminal_", "terminal"),
        ("tools_", "tools"),
        ("ui_", "ui"),
        ("app_", "app"),
        ("goal_", "goal"),
        ("skill_", "skill"),
        ("plan_", "plan"),
        ("annotation_", "annotation"),
    ] {
        if let Some(tail) = rest.strip_prefix(prefix) {
            return format!("{namespace}.{tail}");
        }
    }
    rest.to_owned()
}

/// True when the tool changes project state (or runs a command) under this input.
///
/// Accepts both canonical `namespace.tool` names and OpenCode/MCP underscore
/// names (`fnscope_workspace_write_file`).
pub(crate) fn tool_is_mutating(tool: &str, input: &Value) -> bool {
    let suffix = tool_suffix(tool).replace('.', "_");
    match suffix.as_str() {
        "workspace_write_file"
        | "workspace_patch_file"
        | "workspace_scanProject"
        | "workspace_applyFix"
        | "terminal_run"
        | "terminal_send"
        | "annotation_note"
        | "annotation_setStatus"
        | "annotation_reply"
        | "annotation_markInProgress"
        | "blueprint_upsertSchema"
        | "blueprint_upsertDraft"
        | "blueprint_upsertEdge"
        | "blueprint_wireEdge"
        | "blueprint_deleteSchema"
        | "blueprint_deleteDraft"
        | "goal_proposeEdit"
        | "plan_upsert"
        | "plan_delete"
        | "strategy_select"
        | "change_preview"
        | "bash"
        | "write"
        | "edit"
        | "patch" => true,
        "workspace_generateCode" => input.get("dryRun").and_then(Value::as_bool) != Some(true),
        // Live invocation runs project code; a simulated one is read-only.
        "workspace_invokeFn" => input.get("live").and_then(Value::as_bool) != Some(false),
        // A flow executes arbitrary registered steps and a task delegates to a
        // sub-agent with tool access, so both stay conservative.
        "flow_run" | "task" => true,
        _ => crate::agent::tools::api_workbench::is_mutating_suffix(&suffix),
    }
}

/// Extracts the inner fnscope observation object from OpenCode's MCP output text.
fn parsed_tool_output(state: &Value) -> Option<Value> {
    let raw = state.get("output").and_then(Value::as_str)?;
    serde_json::from_str::<Value>(raw)
        .ok()
        .filter(Value::is_object)
}

/// Human-friendly tool action label for the live row.
///
/// Native OpenCode tools (`read`, `edit`, `write`, `patch`, `grep`, `bash`) get
/// the same quiet verbs as fnscope's own tools instead of the old `Run  <name>`
/// fallback; the UI strips the two-space verb seam.
fn tool_action_label(tool: &str, input: &Value) -> String {
    let native = tool_suffix(tool).to_ascii_lowercase();
    match native.as_str() {
        "bash" | "shell" => {
            let command = input
                .get("command")
                .and_then(Value::as_str)
                .unwrap_or("")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if !command.is_empty() {
                let clipped = if command.chars().count() <= 120 {
                    command
                } else {
                    format!("{}…", command.chars().take(119).collect::<String>())
                };
                return format!("Shell  {clipped}");
            }
        }
        "read" => {
            let path = first_string(input, &["filePath", "file_path", "path"]);
            if !path.is_empty() {
                let mut label = format!("Read  {path}");
                if let Some(offset) = input.get("offset").and_then(Value::as_u64) {
                    label.push_str(&format!(" offset={offset}"));
                }
                if let Some(limit) = input.get("limit").and_then(Value::as_u64) {
                    label.push_str(&format!(" limit={limit}"));
                }
                return label;
            }
        }
        "edit" | "multiedit" | "write" | "patch" => {
            let path = first_string(input, &["filePath", "file_path", "path"]);
            if !path.is_empty() {
                let verb = match native.as_str() {
                    "write" => "Write",
                    "patch" => "Patch",
                    _ => "Edit",
                };
                return format!("{verb}  {path}");
            }
        }
        "grep" => {
            let pattern = first_string(input, &["pattern", "query"]);
            if !pattern.is_empty() {
                return format!("Grep  {}", clip_label(&pattern, 100));
            }
        }
        "glob" => {
            let pattern = first_string(input, &["pattern"]);
            if !pattern.is_empty() {
                return format!("Find  {}", clip_label(&pattern, 100));
            }
        }
        "webfetch" => {
            let url = first_string(input, &["url"]);
            if !url.is_empty() {
                return format!("Fetch  {}", clip_label(&url, 100));
            }
        }
        "task" => {
            let description = first_string(input, &["description", "prompt"]);
            if !description.is_empty() {
                return format!("Task  {}", clip_label(&description, 100));
            }
        }
        "todowrite" => return "Tasks  update".to_owned(),
        _ => {}
    }
    let canonical = canonical_tool_name(tool);
    if canonical == "todo_write" {
        return "Tasks  update".to_owned();
    }
    let call = fnscope_agent::ToolCall {
        id: String::new(),
        name: canonical,
        args: input.clone(),
    };
    fnscope_agent::controller::describe_action(&call)
}

/// Summarizes a tool result for the scope's observation row.
fn tool_summary(tool: &str, state: &Value, parsed: Option<&Value>) -> String {
    if let Some(summary) = parsed
        .and_then(|value| value.get("summary"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|summary| !summary.is_empty())
    {
        return summary.to_owned();
    }
    if let Some(title) = state
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|title| !title.is_empty())
    {
        return title.to_owned();
    }
    let preview = state
        .get("output")
        .and_then(Value::as_str)
        .and_then(|output| output.lines().map(str::trim).find(|line| !line.is_empty()))
        .filter(|line| !line.is_empty());
    match preview {
        Some(line) if line.chars().count() <= 120 => line.to_owned(),
        Some(line) => format!("{}…", line.chars().take(119).collect::<String>()),
        None => format!("{} completed", canonical_tool_name(tool)),
    }
}

/// Counts added and removed lines in a unified diff body.
fn diff_line_counts(diff: &str) -> (usize, usize) {
    let mut added = 0usize;
    let mut removed = 0usize;
    for line in diff.lines() {
        if line.starts_with("+++") || line.starts_with("---") {
            continue;
        }
        if line.starts_with('+') {
            added += 1;
        } else if line.starts_with('-') {
            removed += 1;
        }
    }
    (added, removed)
}

/// Builds a minimal unified-style diff from an edit's old/new strings.
fn synthetic_edit_diff(old: &str, new: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for line in old.lines() {
        lines.push(format!("-{line}"));
    }
    for line in new.lines() {
        lines.push(format!("+{line}"));
    }
    lines.join("\n")
}

/// Native OpenCode file-change payload for the UI's grouped edit cards.
///
/// Edit/write/patch parts already carry a unified diff in `state.metadata.diff`
/// (or `filediff.diff`); when an engine omits it the diff is synthesized from
/// the tool input so the row still renders as a real change instead of an
/// opaque "applied successfully" line.
fn native_file_change(tool: &str, state: &Value, input: &Value) -> Option<Value> {
    let native = tool_suffix(tool).to_ascii_lowercase();
    if !matches!(native.as_str(), "edit" | "multiedit" | "write" | "patch") {
        return None;
    }
    let metadata = state.get("metadata").cloned().unwrap_or_else(|| json!({}));
    let mut path = first_string(&metadata, &["filepath", "filePath", "path"]);
    if path.is_empty() {
        path = first_string(input, &["filePath", "file_path", "path"]);
    }
    if path.is_empty() {
        let title = first_string(state, &["title"]);
        if title.contains('/') || title.contains('\\') || title.contains('.') {
            path = title;
        }
    }
    if path.is_empty() {
        return None;
    }
    let mut diff = first_string(&metadata, &["diff", "patch"]);
    if diff.is_empty() {
        if let Some(filediff) = metadata.get("filediff") {
            diff = first_string(filediff, &["diff", "patch"]);
        }
    }
    if diff.is_empty() {
        match native.as_str() {
            "edit" | "multiedit" => {
                if let Some(edits) = input.get("edits").and_then(Value::as_array) {
                    let parts: Vec<String> = edits
                        .iter()
                        .map(|edit| {
                            let old = first_string(edit, &["oldString", "old_string"]);
                            let new = first_string(edit, &["newString", "new_string"]);
                            synthetic_edit_diff(&old, &new)
                        })
                        .filter(|part| !part.is_empty())
                        .collect();
                    diff = parts.join("\n");
                } else {
                    let old = first_string(input, &["oldString", "old_string"]);
                    let new = first_string(input, &["newString", "new_string"]);
                    diff = synthetic_edit_diff(&old, &new);
                }
            }
            "write" => {
                let content = first_string(input, &["content"]);
                if !content.is_empty() {
                    diff = content
                        .lines()
                        .map(|line| format!("+{line}"))
                        .collect::<Vec<_>>()
                        .join("\n");
                }
            }
            _ => {}
        }
    }
    if diff.trim().is_empty() {
        return None;
    }
    let (lines_added, lines_removed) = diff_line_counts(&diff);
    let created = metadata.get("exists").and_then(Value::as_bool) == Some(false)
        || diff.contains("new file mode")
        || diff.contains("--- /dev/null")
        || diff.lines().any(|line| line.trim() == "--- /dev/null");
    Some(json!({
        "path": path,
        "linesAdded": lines_added,
        "linesRemoved": lines_removed,
        "diff": diff,
        "created": created,
    }))
}

/// Native OpenCode shell-run payload; `shellId` stays empty because native bash
/// runs outside fnscope's PTY registry and has no terminal session to open.
fn native_shell_run(state: &Value, input: &Value) -> Option<Value> {
    let command = first_string(input, &["command"]);
    if command.is_empty() {
        return None;
    }
    let metadata = state.get("metadata").cloned().unwrap_or_else(|| json!({}));
    let mut output = first_string(&metadata, &["output"]);
    if output.is_empty() {
        output = first_string(state, &["output"]);
    }
    let exit_code = metadata
        .get("exit")
        .or_else(|| metadata.get("exitCode"))
        .or_else(|| state.get("exitCode"))
        .and_then(Value::as_i64)
        .or_else(|| (state.get("status").and_then(Value::as_str) == Some("error")).then_some(1));
    Some(json!({
        "shellId": "",
        "command": command,
        "output": output,
        "exitCode": exit_code,
    }))
}

/// Parses OpenCode grep output lines (`path:line:text` or `path:line:col:text`).
fn parse_grep_output(output: &str) -> Vec<Value> {
    let mut matches = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim_end();
        if trimmed.trim().is_empty() {
            continue;
        }
        let mut parts = trimmed.splitn(3, ':');
        let (Some(path), Some(line_part), Some(rest)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let Ok(line_no) = line_part.trim().parse::<u64>() else {
            continue;
        };
        let text = match rest.split_once(':') {
            Some((column, tail)) if column.trim().parse::<u64>().is_ok() => tail,
            _ => rest,
        };
        if path.trim().is_empty() {
            continue;
        }
        matches.push(json!({
            "path": path.trim(),
            "line": line_no,
            "text": text.trim(),
        }));
    }
    matches
}

/// Native OpenCode search payload for `Grep` rows, match pills and hit lists.
fn native_search_run(tool: &str, state: &Value, input: &Value) -> Option<Value> {
    let native = tool_suffix(tool).to_ascii_lowercase();
    if native != "grep" {
        return None;
    }
    let metadata = state.get("metadata").cloned().unwrap_or_else(|| json!({}));
    let mut matches: Vec<Value> = Vec::new();
    if let Some(rows) = metadata.get("matches").and_then(Value::as_array) {
        for row in rows.iter().take(200) {
            let path = first_string(row, &["path", "file", "filePath"]);
            let line = row
                .get("line")
                .or_else(|| row.get("lineNumber"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let text = first_string(row, &["text", "content", "match", "lineText"]);
            if !path.is_empty() && line > 0 {
                matches.push(json!({ "path": path, "line": line, "text": text }));
            }
        }
    }
    if matches.is_empty() {
        let output = first_string(state, &["output"]);
        matches = parse_grep_output(&output);
    }
    let pattern = first_string(input, &["pattern", "query"]);
    if pattern.is_empty() && matches.is_empty() {
        return None;
    }
    let scope = first_string(input, &["path"]);
    let glob = first_string(input, &["include", "glob"]);
    Some(json!({
        "pattern": pattern,
        "scope": scope,
        "glob": glob,
        "matches": matches,
        "count": matches.len(),
    }))
}

/// Structured JSON for native OpenCode tools; `None` falls back to their text.
fn native_structured_output(tool: &str, state: &Value, input: &Value) -> Option<String> {
    let value = if let Some(file) = native_file_change(tool, state, input) {
        Some(file)
    } else if matches!(
        tool_suffix(tool).to_ascii_lowercase().as_str(),
        "bash" | "shell"
    ) {
        native_shell_run(state, input)
    } else {
        native_search_run(tool, state, input)
    };
    value.map(|value| value.to_string())
}

/// Structured output the UI can render: the tool's data payload, else its text.
fn observation_output(
    tool: &str,
    input: &Value,
    parsed: Option<&Value>,
    state: &Value,
) -> Option<String> {
    if let Some(parsed) = parsed {
        if let Some(data) = parsed.get("data").filter(|data| !data.is_null()) {
            return Some(data.to_string());
        }
        let text = parsed
            .get("content")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter(|item| item.get("type").and_then(Value::as_str) == Some("text"))
                    .filter_map(|item| item.get("text").and_then(Value::as_str))
                    .filter(|text| !text.trim().is_empty())
                    .collect::<Vec<_>>()
                    .join("\n\n")
            })
            .unwrap_or_default();
        if !text.trim().is_empty() {
            return Some(text);
        }
        return None;
    }
    if let Some(structured) = native_structured_output(tool, state, input) {
        return Some(structured);
    }
    state
        .get("output")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .filter(|output| !output.trim().is_empty())
}

/// Paths a mutating tool touched, for the UI's refresh event.
fn invalidated_paths(input: &Value, data: &Value) -> Vec<String> {
    let mut paths = Vec::new();
    if let Some(path) = data.get("path").and_then(Value::as_str) {
        paths.push(path.to_owned());
    }
    if let Some(files) = data.get("files").and_then(Value::as_array) {
        paths.extend(files.iter().filter_map(Value::as_str).map(str::to_owned));
    }
    if paths.is_empty() {
        if let Some(path) = input.get("path").and_then(Value::as_str) {
            paths.push(path.to_owned());
        }
    }
    paths
}

/// Maps an OpenCode `tokens` object; cache reads are reported separately.
fn tokens_usage(tokens: Option<&Value>) -> Option<AssistantUsage> {
    let tokens = tokens?;
    let number = |key: &str| tokens.get(key).and_then(Value::as_u64).unwrap_or(0);
    let input = number("input");
    let output = number("output");
    let reasoning = number("reasoning");
    let cached = tokens
        .pointer("/cache/read")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let total = tokens
        .get("total")
        .and_then(Value::as_u64)
        .unwrap_or(input + output + reasoning);
    Some(AssistantUsage {
        input_tokens: input,
        output_tokens: output,
        reasoning_tokens: reasoning,
        cached_tokens: cached,
        total_tokens: total,
    })
}

/// Per-call bookkeeping so polling snapshots emit each event exactly once.
#[derive(Default)]
struct ToolTrack {
    proposed: bool,
    started: bool,
    observed: bool,
    last_status: Option<String>,
}

/// Step bookkeeping for one OpenCode assistant message.
#[derive(Default)]
struct StepTrack {
    step: usize,
    /// True once OpenCode actually returned reasoning, so no empty row is faked.
    thought_started: bool,
    thought_done: bool,
    finished: bool,
    reasoning_text: String,
    /// First observation time, the fallback duration when parts carry no clock.
    started_at: Option<Instant>,
    /// When reasoning first appeared, preferred for the fallback duration.
    thought_started_at: Option<Instant>,
    interim_emitted: bool,
    text_parts: HashMap<String, String>,
    /// OpenCode part id -> part type (`reasoning`, `text`, `tool`, ...).
    part_types: HashMap<String, String>,
    finish_reason: Option<String>,
}

/// Pure-ish translator from OpenCode message snapshots to fnscope agent events.
struct TurnState {
    baseline: HashSet<String>,
    /// Message ids the SSE stream identified as assistant messages.
    assistant_messages: HashSet<String>,
    ordered_messages: Vec<String>,
    steps: HashMap<String, StepTrack>,
    next_step: usize,
    tools: HashMap<String, ToolTrack>,
    tasks: Vec<TaskItem>,
    /// Newest model id reported by message info (`provider/model`).
    model: Option<String>,
    /// Per-message token totals; later snapshots replace earlier ones.
    usage_messages: HashMap<String, AssistantUsage>,
    /// Per-step-finish token totals, the fallback when message info has none.
    usage_steps: HashMap<String, AssistantUsage>,
    /// Coordinator that syncs external edits before the UI reloads.
    rescan: Option<Arc<RescanCoordinator>>,
    /// Workspace scope id for the rescan.
    project_scope_id: String,
    /// OpenCode child session id -> fnscope child scope id.
    child_sessions: HashMap<String, String>,
    /// Ledger row id per child session, so cancel can mark it.
    child_rows: HashMap<String, String>,
    /// Message ids that belong to a child, excluded from the parent's answer.
    child_message_ids: HashSet<String>,
    /// Monotonic child scope suffix within this turn.
    next_child: usize,
    /// First provider/session failure observed for this turn, if any.
    error: Option<String>,
}

impl TurnState {
    fn new(baseline: HashSet<String>) -> Self {
        Self {
            baseline,
            assistant_messages: HashSet::new(),
            ordered_messages: Vec::new(),
            steps: HashMap::new(),
            next_step: 1,
            tools: HashMap::new(),
            tasks: Vec::new(),
            model: None,
            usage_messages: HashMap::new(),
            usage_steps: HashMap::new(),
            rescan: None,
            project_scope_id: String::new(),
            child_sessions: HashMap::new(),
            child_rows: HashMap::new(),
            child_message_ids: HashSet::new(),
            next_child: 0,
            error: None,
        }
    }

    /// Keeps the first failure for the turn and traces where it came from.
    fn record_error(&mut self, emitter: &Emitter, source: &str, message: String) -> bool {
        if message.trim().is_empty() || self.error.is_some() {
            return false;
        }
        emitter.trace(
            "error.observed",
            clip_text(&message, 500),
            Some(json!({ "source": source, "error": message })),
        );
        self.error = Some(message);
        true
    }

    /// Attaches the live-sync coordinator; tests keep the plain constructor.
    fn with_rescan(mut self, rescan: Arc<RescanCoordinator>, project_scope_id: String) -> Self {
        self.rescan = Some(rescan);
        self.project_scope_id = project_scope_id;
        self
    }

    /// Syncs external edits before an invalidation so the UI never reloads stale.
    fn sync_workspace(&self, source: &str) -> fnscope_store::GraphChangeSummary {
        match self.rescan.as_ref() {
            Some(rescan) => rescan
                .rescan(&self.project_scope_id, source)
                .unwrap_or_default(),
            None => fnscope_store::GraphChangeSummary::default(),
        }
    }

    /// Records the model and token snapshot carried by one message info object.
    fn observe_message_usage(&mut self, message_id: &str, info: &Value) {
        let provider = info
            .get("providerID")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let model = info
            .get("modelID")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if !model.is_empty() {
            self.model = Some(if provider.is_empty() {
                model.to_owned()
            } else {
                format!("{provider}/{model}")
            });
        }
        if let Some(usage) = tokens_usage(info.get("tokens")) {
            if !usage.is_empty() {
                self.usage_messages.insert(message_id.to_owned(), usage);
            }
        }
    }

    /// Records one step-finish part's token snapshot, deduped by part id.
    fn observe_step_usage(&mut self, part_id: &str, part: &Value) {
        if let Some(usage) = tokens_usage(part.get("tokens")) {
            if !usage.is_empty() {
                self.usage_steps.insert(part_id.to_owned(), usage);
            }
        }
    }

    /// Turn totals: per-message snapshots win, step-finish parts are the fallback.
    fn turn_usage(&self) -> TurnUsage {
        let source = if self.usage_messages.is_empty() {
            &self.usage_steps
        } else {
            &self.usage_messages
        };
        let mut usage = AssistantUsage::default();
        for entry in source.values() {
            usage.input_tokens += entry.input_tokens;
            usage.output_tokens += entry.output_tokens;
            usage.reasoning_tokens += entry.reasoning_tokens;
            usage.cached_tokens += entry.cached_tokens;
            usage.total_tokens += entry.total_tokens;
        }
        TurnUsage {
            model: self.model.clone(),
            usage,
        }
    }
    fn has_new_assistant(&self) -> bool {
        !self.ordered_messages.is_empty()
    }

    /// True when the latest assistant message finished its final step.
    fn looks_complete(&self) -> bool {
        self.error.is_some()
            || self.ordered_messages.iter().rev().any(|message_id| {
                self.steps
                    .get(message_id)
                    .and_then(|step| step.finish_reason.as_deref())
                    .is_some_and(step_reason_is_terminal)
            })
    }

    /// True when no tracked OpenCode tool is still pending/running.
    fn no_running_tools(&self) -> bool {
        self.tools.values().all(|track| {
            matches!(
                track.last_status.as_deref(),
                Some("completed") | Some("error")
            )
        })
    }
    fn final_answer(&self) -> String {
        let mut last_nonempty = String::new();
        let mut last_stop = String::new();
        for message_id in &self.ordered_messages {
            let Some(step) = self.steps.get(message_id) else {
                continue;
            };
            let mut text = String::new();
            for value in step.text_parts.values() {
                if !value.trim().is_empty() {
                    if !text.is_empty() {
                        text.push_str("\n\n");
                    }
                    text.push_str(value.trim());
                }
            }
            if text.is_empty() {
                continue;
            }
            last_nonempty = text.clone();
            if step.finish_reason.as_deref() == Some("stop") {
                last_stop = text;
            }
        }
        if !last_stop.is_empty() {
            last_stop
        } else {
            last_nonempty
        }
    }
    fn complete_thought(
        &mut self,
        emitter: &mut Emitter,
        message_id: &str,
        duration_ms: Option<u64>,
    ) {
        let Some(step) = self.steps.get_mut(message_id) else {
            return;
        };
        if step.thought_done || !step.thought_started {
            return;
        }
        step.thought_done = true;
        let text = if step.reasoning_text.trim().is_empty() {
            "Reasoning".to_owned()
        } else {
            step.reasoning_text.trim().to_owned()
        };
        let step_number = step.step;
        let summary = summarize_thought(&text);
        let elapsed = duration_ms.unwrap_or_else(|| {
            step.thought_started_at
                .or(step.started_at)
                .map(|started| started.elapsed().as_millis() as u64)
                .unwrap_or(0)
        });
        emitter.emit(AgentEvent::ThoughtCompleted {
            step: step_number,
            duration_ms: elapsed,
            summary,
            full_text: Some(text),
        });
    }

    /// Emits `StepStarted` once for a newly observed assistant message.
    fn ensure_step(&mut self, message_id: &str, emitter: &mut Emitter) -> usize {
        if let Some(step) = self.steps.get(message_id) {
            return step.step;
        }
        let step_number = self.next_step;
        self.next_step += 1;
        // Child messages stream into their own scope; the parent answer stays theirs-free.
        if !self.child_message_ids.contains(message_id) {
            self.ordered_messages.push(message_id.to_owned());
        }
        self.steps.insert(
            message_id.to_owned(),
            StepTrack {
                step: step_number,
                started_at: Some(Instant::now()),
                ..StepTrack::default()
            },
        );
        emitter.emit(AgentEvent::StepStarted {
            step: step_number,
            max_steps: 24,
        });
        step_number
    }
    fn observe_reasoning_part(&mut self, message_id: &str, part: &Value, emitter: &mut Emitter) {
        let text = part.get("text").and_then(Value::as_str).unwrap_or("");
        let end = part.pointer("/time/end").and_then(Value::as_u64);
        let start = part.pointer("/time/start").and_then(Value::as_u64);
        let mut start_thought = false;
        if let Some(step) = self.steps.get_mut(message_id) {
            // Deltas accumulated the real streamed text; a full snapshot only wins when
            // it is at least as complete, so a late empty/partial snapshot cannot erase it.
            if !text.trim().is_empty()
                && text.chars().count() >= step.reasoning_text.chars().count()
            {
                step.reasoning_text = text.to_owned();
            }
            if !step.reasoning_text.trim().is_empty() && !step.thought_started {
                step.thought_started = true;
                step.thought_started_at = Some(Instant::now());
                start_thought = true;
            }
        }
        if start_thought {
            if let Some(step) = self.steps.get(message_id) {
                emitter.emit(AgentEvent::ThoughtStarted { step: step.step });
            }
        }
        if end.is_some() {
            let duration = match (start, end) {
                (Some(start), Some(end)) => Some(end.saturating_sub(start)),
                _ => None,
            };
            self.complete_thought(emitter, message_id, duration);
        }
    }

    /// Applies one streamed `message.part.delta` (reasoning/thought or visible text).
    fn observe_delta(
        &mut self,
        message_id: &str,
        part_id: &str,
        field: &str,
        delta: &str,
        emitter: &mut Emitter,
    ) {
        if delta.is_empty() {
            return;
        }
        let mut start_thought = false;
        let mut emit_delta: Option<(usize, String)> = None;
        if let Some(step) = self.steps.get_mut(message_id) {
            let part_type = step
                .part_types
                .get(part_id)
                .map(String::as_str)
                .unwrap_or("");
            match (part_type, field) {
                ("reasoning", "text") => {
                    if !step.thought_done {
                        if !step.thought_started {
                            step.thought_started = true;
                            step.thought_started_at = Some(Instant::now());
                            start_thought = true;
                        }
                        step.reasoning_text.push_str(delta);
                        emit_delta = Some((step.step, delta.to_owned()));
                    }
                }
                ("text", "text") => {
                    step.text_parts
                        .entry(part_id.to_owned())
                        .or_default()
                        .push_str(delta);
                }
                _ => {}
            }
        }
        if start_thought {
            if let Some(step) = self.steps.get(message_id) {
                emitter.emit(AgentEvent::ThoughtStarted { step: step.step });
            }
        }
        if let Some((step, text)) = emit_delta {
            emitter.emit(AgentEvent::ThoughtDelta { step, text });
        }
    }

    /// Emits the step's accumulated prose once, before its first tool or at a
    /// non-final step finish, so milestones appear as soon as text completes.
    fn flush_interim_text(&mut self, message_id: &str, emitter: &mut Emitter) {
        let Some(step) = self.steps.get_mut(message_id) else {
            return;
        };
        if step.interim_emitted {
            return;
        }
        let content = step
            .text_parts
            .values()
            .map(|text| text.trim())
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        if content.is_empty() {
            return;
        }
        step.interim_emitted = true;
        let step_number = step.step;
        emitter.emit(AgentEvent::InterimMessage {
            step: step_number,
            content,
        });
    }

    /// Links one OpenCode child session to its own fnscope scope and tree row.
    ///
    /// The child keeps a separate emitter, so its thoughts and tools land in
    /// `s<parent>.<k>` and never leak into the parent's final answer.
    fn register_child(
        &mut self,
        child_id: &str,
        call_id: &str,
        input: &Value,
        emitter: &mut Emitter,
    ) {
        if self.child_sessions.contains_key(child_id) {
            return;
        }
        let Some(assistant_seq) = emitter
            .scope_id
            .strip_prefix('s')
            .and_then(|rest| rest.split('.').next())
            .and_then(|seq| seq.parse::<i64>().ok())
        else {
            return;
        };
        self.next_child += 1;
        let child_scope = format!("{}.{}", emitter.scope_id, self.next_child);
        let label = input
            .get("description")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .unwrap_or("Sub-agent")
            .to_owned();
        let _ = emitter.store.open_agent_scope(
            &child_scope,
            &emitter.session_id,
            assistant_seq,
            Some(&emitter.scope_id),
            "build",
            &label,
        );
        let now = chrono::Utc::now().to_rfc3339();
        if let Ok(row) = emitter
            .store
            .register_agent_session(&fnscope_store::AgentSession {
                id: String::new(),
                project_scope_id: self.project_scope_id.clone(),
                session_kind: "subagent".to_owned(),
                parent_session_id: None,
                parent_action_id: Some(call_id.to_owned()),
                owner_key: Some(format!("subagent:{child_id}")),
                engine_id: "opencode".to_owned(),
                external_session_id: Some(child_id.to_owned()),
                event_scope_id: child_scope.clone(),
                label,
                interaction_mode: "read_only".to_owned(),
                model: None,
                thinking: None,
                status: "running".to_owned(),
                created_at: now.clone(),
                updated_at: now,
            })
        {
            self.child_rows.insert(child_id.to_owned(), row.id);
        }
        self.child_sessions.insert(child_id.to_owned(), child_scope);
    }
    fn observe_tool_part(&mut self, message_id: &str, part: &Value, emitter: &mut Emitter) {
        let tool = part
            .get("tool")
            .and_then(Value::as_str)
            .unwrap_or("tool")
            .to_owned();
        let call_id = part
            .get("callID")
            .or_else(|| part.get("id"))
            .and_then(Value::as_str)
            .unwrap_or("opencode-tool")
            .to_owned();
        let state = part.get("state").cloned().unwrap_or_else(|| json!({}));
        let status = state
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("pending")
            .to_owned();
        let input = state.get("input").cloned().unwrap_or_else(|| json!({}));
        let input_is_empty = input.as_object().is_some_and(|object| object.is_empty());
        let (propose, start, completed, failed) = {
            let track = self.tools.entry(call_id.clone()).or_default();
            track.last_status = Some(status.clone());
            let propose = !track.proposed && (status != "pending" || !input_is_empty);
            if propose {
                track.proposed = true;
            }
            // A tool is only "started" once OpenCode reports it running (or has
            // already advanced past pending in a coalesced snapshot).
            let start = track.proposed
                && !track.started
                && matches!(status.as_str(), "running" | "completed" | "error");
            if start {
                track.started = true;
            }
            let completed = !track.observed && status == "completed";
            if completed {
                track.observed = true;
            }
            let failed = !track.observed && status == "error";
            if failed {
                track.observed = true;
            }
            (propose, start, completed, failed)
        };
        // A task tool names its child session; register it before parts stream in.
        if tool == "task" {
            if let Some(child_id) = state
                .pointer("/metadata/sessionId")
                .or_else(|| state.pointer("/metadata/session_id"))
                .and_then(Value::as_str)
            {
                self.register_child(child_id, &call_id, &input, emitter);
            }
        }
        if propose {
            self.flush_interim_text(message_id, emitter);
            emitter.emit(AgentEvent::ActionProposed {
                call_id: call_id.clone(),
                tool: canonical_tool_name(&tool),
                args_preview: args_preview(&input, 600),
                args: Some(input.clone()),
                risk: "unknown".to_owned(),
                reason: None,
            });
        }
        if start {
            emitter.emit(AgentEvent::ActionStarted {
                call_id: call_id.clone(),
                label: tool_action_label(&tool, &input),
            });
        }
        if completed {
            let parsed = parsed_tool_output(&state);
            let duration = match (
                state.pointer("/time/start").and_then(Value::as_u64),
                state.pointer("/time/end").and_then(Value::as_u64),
            ) {
                (Some(start), Some(end)) => Some(end.saturating_sub(start)),
                _ => None,
            };
            let summary = tool_summary(&tool, &state, parsed.as_ref());
            let output = observation_output(&tool, &input, parsed.as_ref(), &state);
            emitter.emit(AgentEvent::Observation {
                call_id: call_id.clone(),
                ok: true,
                summary,
                simulated: false,
                duration_ms: duration,
                child_scope_id: None,
                output,
            });
            if canonical_tool_name(&tool) == "todo_write" {
                if let Some(tasks) = tasks_from_tool_output(parsed.as_ref()) {
                    if tasks != self.tasks {
                        self.tasks = tasks.clone();
                        emitter.emit(AgentEvent::TasksUpdated { tasks });
                    }
                }
            }
            if tool_is_mutating(&tool, &input) {
                let data = parsed
                    .as_ref()
                    .and_then(|value| value.get("data"))
                    .unwrap_or(&Value::Null);
                // Sync SQLite first: the UI reloads the graph on invalidation.
                let source = if tool == "bash" { "shell" } else { "tool" };
                let summary = self.sync_workspace(source);
                let mut paths = invalidated_paths(&input, data);
                if paths.is_empty() {
                    paths = summary.changed_paths;
                }
                emitter.emit(AgentEvent::WorkspaceInvalidated { paths });
            }
        }
        if failed {
            emitter.emit(AgentEvent::ActionFailed {
                call_id: call_id.clone(),
                error: tool_error_text(&tool, &state),
                retryable: true,
            });
        }
    }
    fn observe_step_finish(&mut self, message_id: &str, part: &Value, emitter: &mut Emitter) {
        let part_id = part.get("id").and_then(Value::as_str).unwrap_or("");
        if !part_id.is_empty() {
            self.observe_step_usage(part_id, part);
        }
        let reason = part
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or("stop")
            .to_owned();
        if !self.child_message_ids.contains(message_id) {
            if let Some(message) = step_finish_error(&reason, part) {
                self.record_error(emitter, &format!("step-finish:{reason}"), message);
            }
        }
        self.complete_thought(emitter, message_id, None);
        if let Some(step) = self.steps.get_mut(message_id) {
            if !step.finished {
                step.finished = true;
                step.finish_reason = Some(reason.clone());
            }
        }
        if reason != "stop" {
            self.flush_interim_text(message_id, emitter);
        }
    }

    /// Applies one OpenCode part snapshot (from polling or SSE part events).
    fn observe_part(&mut self, message_id: &str, part: &Value, emitter: &mut Emitter) {
        let part_type = part.get("type").and_then(Value::as_str).unwrap_or("");
        let part_id = part.get("id").and_then(Value::as_str).unwrap_or("");
        if !part_id.is_empty() && !part_type.is_empty() {
            if let Some(step) = self.steps.get_mut(message_id) {
                step.part_types
                    .insert(part_id.to_owned(), part_type.to_owned());
            }
        }
        match part_type {
            "reasoning" => self.observe_reasoning_part(message_id, part, emitter),
            "text" => {
                let text = part.get("text").and_then(Value::as_str).unwrap_or("");
                if let Some(step) = self.steps.get_mut(message_id) {
                    let existing = step.text_parts.get(part_id).cloned().unwrap_or_default();
                    if text.chars().count() >= existing.chars().count() {
                        step.text_parts.insert(part_id.to_owned(), text.to_owned());
                    }
                }
            }
            "tool" => self.observe_tool_part(message_id, part, emitter),
            "step-finish" => self.observe_step_finish(message_id, part, emitter),
            _ => {}
        }
    }

    /// Processes one message snapshot and emits only newly observed transitions.
    fn observe_messages(&mut self, messages: &[Value], emitter: &mut Emitter) {
        for message in messages {
            let Some(info) = message.get("info") else {
                continue;
            };
            if info.get("role").and_then(Value::as_str) != Some("assistant") {
                continue;
            }
            let Some(message_id) = info.get("id").and_then(Value::as_str) else {
                continue;
            };
            if self.baseline.contains(message_id) {
                continue;
            }
            self.assistant_messages.insert(message_id.to_owned());
            self.observe_message_usage(message_id, info);
            if !self.child_message_ids.contains(message_id) {
                if let Some(message) = message_error_message(info) {
                    self.record_error(emitter, "message.info.error", message);
                }
            }
            self.ensure_step(message_id, emitter);
            let parts = message
                .get("parts")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            for part in &parts {
                self.observe_part(message_id, part, emitter);
            }
        }
    }

    /// Processes one OpenCode SSE event (`{id,type,properties}`) for this session.
    fn observe_event(&mut self, session_id: &str, event: &Value, emitter: &mut Emitter) {
        let event_type = event.get("type").and_then(Value::as_str).unwrap_or("");
        let props = event.get("properties").cloned().unwrap_or(Value::Null);
        let event_session = props
            .get("sessionID")
            .and_then(Value::as_str)
            .or_else(|| props.pointer("/info/sessionID").and_then(Value::as_str))
            .or_else(|| props.pointer("/part/sessionID").and_then(Value::as_str));
        let child_scope = event_session
            .filter(|value| *value != session_id)
            .and_then(|value| self.child_sessions.get(value).cloned());
        if event_session.is_some_and(|value| value != session_id) && child_scope.is_none() {
            return;
        }
        // Child frames persist into their own scope; they never shape the parent answer.
        let is_child = child_scope.is_some();
        let mut child_emitter = child_scope.as_ref().map(|child| {
            Emitter::with_tracer(
                Arc::clone(&emitter.store),
                emitter.session_id.clone(),
                child.clone(),
                emitter.tracer.clone(),
            )
        });
        let target = child_emitter.as_mut().unwrap_or(emitter);
        match event_type {
            "message.updated" => {
                let Some(info) = props.get("info") else {
                    return;
                };
                let Some(message_id) = info.get("id").and_then(Value::as_str) else {
                    return;
                };
                if self.baseline.contains(message_id) {
                    return;
                }
                if info.get("role").and_then(Value::as_str) == Some("assistant") {
                    if is_child {
                        self.child_message_ids.insert(message_id.to_owned());
                    }
                    self.assistant_messages.insert(message_id.to_owned());
                    self.observe_message_usage(message_id, info);
                    if !is_child {
                        if let Some(message) = message_error_message(info) {
                            self.record_error(target, "message.info.error", message);
                        }
                    }
                    self.ensure_step(message_id, target);
                }
            }
            "message.part.updated" => {
                let Some(part) = props.get("part") else {
                    return;
                };
                let Some(message_id) = part.get("messageID").and_then(Value::as_str) else {
                    return;
                };
                if self.baseline.contains(message_id)
                    || !self.assistant_messages.contains(message_id)
                {
                    return;
                }
                if is_child {
                    self.child_message_ids.insert(message_id.to_owned());
                }
                self.ensure_step(message_id, target);
                let part = part.clone();
                self.observe_part(message_id, &part, target);
            }
            "message.part.delta" => {
                let Some(message_id) = props.get("messageID").and_then(Value::as_str) else {
                    return;
                };
                if self.baseline.contains(message_id)
                    || !self.assistant_messages.contains(message_id)
                {
                    return;
                }
                if is_child {
                    self.child_message_ids.insert(message_id.to_owned());
                }
                let part_id = props.get("partID").and_then(Value::as_str).unwrap_or("");
                let field = props.get("field").and_then(Value::as_str).unwrap_or("");
                let delta = props.get("delta").and_then(Value::as_str).unwrap_or("");
                self.observe_delta(message_id, part_id, field, delta, target);
            }
            "todo.updated" => {
                if is_child {
                    return;
                }
                if let Some(todos) = props
                    .get("todos")
                    .and_then(Value::as_array)
                    .or_else(|| props.get("items").and_then(Value::as_array))
                {
                    self.observe_todos(todos, target);
                }
            }
            _ => {}
        }
    }

    /// Finalizes any open thought and emits the final reply once the session idles.
    fn finish(&mut self, emitter: &mut Emitter) -> String {
        let message_ids: Vec<String> = self.ordered_messages.clone();
        for message_id in &message_ids {
            self.complete_thought(emitter, message_id, None);
        }
        // A provider that kept its message unfinished still has partial reasoning.
        for message_id in &message_ids {
            if let Some(step) = self.steps.get(message_id) {
                if !step.thought_done {
                    self.complete_thought(emitter, message_id, None);
                }
            }
        }
        let answer = self.final_answer();
        if self.error.is_none() && !answer.trim().is_empty() {
            emitter.emit(AgentEvent::FinalReply {
                content: answer.clone(),
            });
        }
        answer
    }

    /// Emits TasksUpdated only when the mapped task rows changed.
    fn observe_todos(&mut self, todos: &[Value], emitter: &mut Emitter) {
        let tasks = todos_to_tasks(todos);
        if tasks != self.tasks {
            self.tasks = tasks.clone();
            emitter.emit(AgentEvent::TasksUpdated { tasks });
        }
    }
}

/// Runs one assistant turn through the OpenCode sidecar and mirrors it as a scope.
pub fn run_turn(
    manager: &OpencodeManager,
    input: OpencodeTurnInput,
) -> anyhow::Result<AgentTurnResult> {
    let started = Instant::now();
    let scope_id = format!("s{}", input.assistant_seq);
    let trace_key = input
        .watcher_id
        .as_deref()
        .map(|watcher_id| watcher_scope_key(&input.project_scope_id, watcher_id))
        .unwrap_or_else(|| input.project_scope_id.clone());
    input.store.open_agent_scope(
        &scope_id,
        &input.session_id,
        input.assistant_seq,
        None,
        &input.mode,
        "Execution Scope",
    )?;
    let tracer = Arc::new(Tracer::new(
        Arc::clone(&input.store),
        input.session_id.clone(),
        scope_id.clone(),
        Some(trace_log_path(&trace_key)),
    ));
    tracer.record(
        "turn.start",
        format!(
            "runtime={} session={} project={} mode={}",
            manager.effective_runtime(),
            input.session_id,
            input.project_scope_id,
            input.mode
        ),
        Some(json!({
            "runtime": manager.effective_runtime(),
            "binary": manager.binary_display(),
            "available": manager.binary_available(),
            "model": manager.settings.model,
            "agent": manager.settings.agent,
            "toolMode": manager.tool_mode(),
            "toolModeEnvOverride": manager.tool_mode_env_override(),
            "cliBinary": resolve_fnscope_binary().map(|path| path.to_string_lossy().into_owned()),
            "assistantSessionId": input.session_id,
            "projectScopeId": input.project_scope_id,
            "watcherId": input.watcher_id,
            "assistantSeq": input.assistant_seq,
            "root": input.root.to_string_lossy(),
            "mcpBaseUrl": input.mcp_base_url,
            "questionChars": input.question.chars().count(),
            "contextChars": input.context.chars().count(),
        })),
    );
    manager.set_active_tracer(&trace_key, Arc::clone(&tracer));
    let mut emitter = Emitter::with_tracer(
        Arc::clone(&input.store),
        input.session_id.clone(),
        scope_id.clone(),
        Some(Arc::clone(&tracer)),
    );
    emitter.emit(AgentEvent::ScopeOpened {
        scope_id: scope_id.clone(),
        assistant_seq: input.assistant_seq,
        mode: input.mode.clone(),
        title: "Execution Scope".to_owned(),
    });
    let result = run_sidecar_turn(manager, &input, &mut emitter);
    manager.clear_active_tracer(&trace_key);
    let (reason, mut answer, turn_usage) = match result {
        Ok(done) => {
            let (reason, answer, usage) = done;
            tracer.record(
                "turn.finish",
                format!(
                    "reason={reason} answerChars={} model={} tokens={}",
                    answer.chars().count(),
                    usage.model.as_deref().unwrap_or("none"),
                    usage.usage.total_tokens
                ),
                None,
            );
            (reason, answer, usage)
        }
        Err(error) => {
            tracer.record(
                "turn.error",
                clip_text(&error.to_string(), 600),
                Some(json!({ "error": error.to_string() })),
            );
            if input.retry_on_transport_failure && is_retryable_sidecar_error(&error) {
                manager.clear_active_tracer(&trace_key);
                return Err(error);
            }
            (
                "error",
                format!("OpenCode sidecar failed: {error}"),
                TurnUsage::default(),
            )
        }
    };
    let status = match reason {
        "final" => "complete",
        "error" => "failed",
        _ => "interrupted",
    };
    // A last check before sealing catches shell edits that emitted no tool path.
    if emitter.wrote {
        let _ = input.rescan.rescan(&input.project_scope_id, "agent");
    }
    if reason == "error" {
        if answer.trim().is_empty() {
            answer = "OpenCode turn failed without an error message.".to_owned();
        }
        emit_engine_failure(&mut emitter, answer.trim());
    }
    input.store.update_assistant_message(
        &input.session_id,
        input.assistant_seq,
        status,
        Some(&answer),
        None,
    )?;
    let usage_json = (!turn_usage.usage.is_empty())
        .then(|| serde_json::to_string(&turn_usage.usage).ok())
        .flatten();
    input.store.set_assistant_message_meta(
        &input.session_id,
        input.assistant_seq,
        turn_usage.model.as_deref(),
        usage_json.as_deref(),
        Some(started.elapsed().as_millis() as i64),
    )?;
    emitter.emit(AgentEvent::ScopeSealed {
        reason: reason.to_owned(),
    });
    input
        .store
        .seal_agent_scope(&input.session_id, &scope_id, "sealed", reason)?;
    tracer.record(
        "turn.seal",
        format!("status={status} reason={reason} wrote={}", emitter.wrote),
        None,
    );
    if let Some(error) = emitter.error.clone() {
        tracer.record("turn.persist_failed", error.clone(), None);
        anyhow::bail!("could not persist an OpenCode agent event: {error}");
    }
    Ok(AgentTurnResult {
        scope_id,
        answer,
        status: status.to_owned(),
        reason: match reason {
            "final" => "final",
            "cancelled" => "cancelled",
            "step_limit" => "step_limit",
            _ => "error",
        },
        wrote: emitter.wrote,
        model: turn_usage.model,
        usage: (!turn_usage.usage.is_empty()).then_some(turn_usage.usage),
        duration_ms: started.elapsed().as_millis() as i64,
    })
}

/// Emits the engine-level failure row users see before a failed scope seals.
fn emit_engine_failure(emitter: &mut Emitter, message: &str) {
    emitter.emit(AgentEvent::ActionFailed {
        call_id: "engine".to_owned(),
        error: message.to_owned(),
        retryable: false,
    });
}

/// Compact fingerprint of an OpenCode snapshot, used for change-only poll traces.
fn snapshot_fingerprint(messages: &[Value], busy: bool, tasks: usize) -> String {
    let mut tools: Vec<String> = Vec::new();
    let mut assistant = 0usize;
    let mut reasoning_ended = 0usize;
    let mut text_chars = 0usize;
    let mut finishes: Vec<String> = Vec::new();
    for message in messages {
        let Some(info) = message.get("info") else {
            continue;
        };
        if info.get("role").and_then(Value::as_str) != Some("assistant") {
            continue;
        }
        assistant += 1;
        for part in message
            .get("parts")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            match part.get("type").and_then(Value::as_str).unwrap_or("") {
                "reasoning" => {
                    if part.pointer("/time/end").is_some() {
                        reasoning_ended += 1;
                    }
                }
                "text" => {
                    text_chars += part
                        .get("text")
                        .and_then(Value::as_str)
                        .map_or(0, |text| text.chars().count());
                }
                "tool" => {
                    let tool = part.get("tool").and_then(Value::as_str).unwrap_or("?");
                    let status = part
                        .pointer("/state/status")
                        .and_then(Value::as_str)
                        .unwrap_or("pending");
                    tools.push(format!("{tool}:{status}"));
                }
                "step-finish" => finishes.push(
                    part.get("reason")
                        .and_then(Value::as_str)
                        .unwrap_or("?")
                        .to_owned(),
                ),
                _ => {}
            }
        }
    }
    tools.sort();
    format!(
        "busy={busy} assistant={assistant} reasoningEnded={reasoning_ended} textChars={text_chars} tasks={tasks} tools=[{}] finishes=[{}]",
        tools.join(","),
        finishes.join(",")
    )
}

/// Blocking SSE stream reader handle; stops within one read timeout on request.
struct SseStream {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl SseStream {
    fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for SseStream {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Opens `GET /event` on the sidecar and streams parsed `data:` payloads over a channel.
///
/// Raw TCP with a short read timeout is used so the reader thread can stop within
/// 200ms when a turn ends, instead of leaking one blocked HTTP thread per turn.
fn spawn_sse_reader(
    base_url: &str,
    tracer: Option<Arc<Tracer>>,
) -> anyhow::Result<(SseStream, mpsc::Receiver<Value>)> {
    let addr = base_url
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .trim_end_matches('/');
    let mut stream = TcpStream::connect(addr)
        .map_err(|error| anyhow::anyhow!("could not connect to {addr}/event: {error}"))?;
    stream.set_read_timeout(Some(Duration::from_millis(200)))?;
    let request = format!(
        "GET /event HTTP/1.1\r\nHost: {addr}\r\nAccept: text/event-stream\r\nConnection: keep-alive\r\n\r\n"
    );
    stream.write_all(request.as_bytes())?;
    stream.flush()?;
    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop);
    let (sender, receiver) = mpsc::channel::<Value>();
    let handle = std::thread::spawn(move || {
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            if thread_stop.load(Ordering::Relaxed) {
                break;
            }
            match stream.read(&mut chunk) {
                Ok(0) => break,
                Ok(read) => {
                    buffer.extend_from_slice(&chunk[..read]);
                    while let Some(position) = buffer.iter().position(|byte| *byte == b'\n') {
                        let line = String::from_utf8_lossy(&buffer[..position])
                            .trim()
                            .to_owned();
                        buffer.drain(..=position);
                        let Some(data) = line.strip_prefix("data:") else {
                            continue;
                        };
                        let data = data.trim();
                        if data.is_empty() {
                            continue;
                        }
                        if let Ok(value) = serde_json::from_str::<Value>(data) {
                            if sender.send(value).is_err() {
                                return;
                            }
                        }
                    }
                }
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock
                        || error.kind() == std::io::ErrorKind::TimedOut =>
                {
                    continue;
                }
                Err(_) => break,
            }
        }
        if let Some(tracer) = tracer.as_deref() {
            tracer.record("sse.closed", "OpenCode event stream closed", None);
        }
    });
    Ok((
        SseStream {
            stop,
            handle: Some(handle),
        },
        receiver,
    ))
}

/// Maps one OpenCode permission/action name to fnscope's policy action + resource args.
fn permission_policy_call(permission: &str, patterns: &[String]) -> (String, Value) {
    let first = patterns.first().map(String::as_str).unwrap_or("*");
    let canonical = canonical_tool_name(permission);
    match canonical.as_str() {
        "terminal.run" | "terminal.send" => {
            (canonical.clone(), json!({ "command": patterns.join(" ") }))
        }
        "workspace.write_file" | "workspace.patch_file" => (canonical, json!({ "path": first })),
        "workspace.generateCode" => {
            // OpenCode asks for every generateCode; treat as a real (non-dry) generation
            // so limited access still prompts while full access allows.
            (canonical, json!({ "dryRun": false }))
        }
        "workspace.read_file" | "workspace.list_dir" | "workspace.search_file" => {
            (canonical, json!({ "path": first }))
        }
        _ => match permission {
            "bash" | "shell" => (
                "terminal.run".to_owned(),
                json!({ "command": patterns.join(" ") }),
            ),
            "edit" | "write" | "patch" => {
                ("workspace.write_file".to_owned(), json!({ "path": first }))
            }
            "webfetch" => ("webfetch".to_owned(), json!({ "url": first })),
            _ => (canonical, json!({})),
        },
    }
}

fn trace_record(
    tracer: Option<&Tracer>,
    stage: &str,
    message: impl Into<String>,
    data: Option<Value>,
) {
    if let Some(tracer) = tracer {
        tracer.record(stage, message, data);
    }
}

fn is_benign_permission_reply_status(status: u16) -> bool {
    // OpenCode answers 404 when an "always" reply already resolved a queued ask.
    status == 404
}

/// Sends one permission decision back to OpenCode.
fn reply_opencode_permission(
    client: &OpenCodeClient,
    request_id: &str,
    reply: &PermissionReply,
) -> anyhow::Result<()> {
    let body = match reply {
        PermissionReply::Once => json!({ "reply": "once" }),
        PermissionReply::Always => json!({ "reply": "always" }),
        PermissionReply::Reject(feedback) => {
            let mut body = json!({ "reply": "reject" });
            if let Some(feedback) = feedback.as_deref().filter(|text| !text.trim().is_empty()) {
                body["message"] = json!(feedback.trim());
            }
            body
        }
    };
    let (status, response) = client.post_json(&format!("/permission/{request_id}/reply"), &body)?;
    if status >= 400 && !is_benign_permission_reply_status(status) {
        anyhow::bail!("OpenCode permission reply failed (HTTP {status}): {response}");
    }
    Ok(())
}

/// Human preview for an approval card; OpenCode's raw `*` pattern is not useful.
fn permission_preview(policy_name: &str, patterns: &[String], args: &Value) -> String {
    match policy_name {
        "terminal.run" | "terminal.send" => {
            let command = args
                .get("command")
                .and_then(Value::as_str)
                .map(|command| clip_text(command, 160))
                .unwrap_or_default();
            if command.is_empty() {
                format!("OpenCode requests {policy_name}")
            } else {
                format!("OpenCode requests {policy_name}: {command}")
            }
        }
        "workspace.write_file" | "workspace.patch_file" => {
            let path = args
                .get("path")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|path| !path.is_empty() && *path != "*");
            match path {
                Some(path) => format!("OpenCode requests {policy_name}: {path}"),
                None => format!("OpenCode requests {policy_name}: a project file"),
            }
        }
        "workspace.generateCode" => {
            "OpenCode requests workspace.generateCode: generate project code".to_owned()
        }
        _ => {
            let detail = patterns
                .iter()
                .map(|pattern| pattern.trim())
                .filter(|pattern| !pattern.is_empty() && *pattern != "*")
                .collect::<Vec<_>>()
                .join(", ");
            if detail.is_empty() {
                format!("OpenCode requests {policy_name}")
            } else {
                format!("OpenCode requests {policy_name}: {detail}")
            }
        }
    }
}

/// Routes one OpenCode permission request through fnscope's policy and UI reply route.
#[allow(clippy::too_many_arguments)]
fn handle_permission_event(
    event: &Value,
    client: &OpenCodeClient,
    input: &OpencodeTurnInput,
    execution_scope: &str,
    deadline: Instant,
    handled: &mut HashSet<String>,
    emitter: &mut Emitter,
    tracer: Option<&Tracer>,
) {
    let props = event.get("properties").cloned().unwrap_or(Value::Null);
    let request_id = props
        .get("id")
        .and_then(Value::as_str)
        .or_else(|| props.get("requestID").and_then(Value::as_str))
        .unwrap_or("")
        .to_owned();
    if request_id.is_empty() || !handled.insert(request_id.clone()) {
        return;
    }
    let permission = props
        .get("permission")
        .and_then(Value::as_str)
        .or_else(|| props.get("action").and_then(Value::as_str))
        .unwrap_or("tool")
        .to_owned();
    let patterns: Vec<String> = props
        .get("patterns")
        .and_then(Value::as_array)
        .or_else(|| props.get("resources").and_then(Value::as_array))
        .map(|values| {
            values
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let (policy_name, args) = permission_policy_call(&permission, &patterns);
    let call = ToolCall {
        id: request_id.clone(),
        name: policy_name.clone(),
        args: args.clone(),
    };
    let mut gate = if input.watcher_id.is_some() {
        // Watcher sidecars have no human approval channel: apply the watcher's
        // hard read-only + allowlist policy and reject any unexpected ask at once.
        ServerPermission::for_session_with_headless(
            execution_scope,
            &input.mode,
            &input.access,
            Arc::clone(&input.store),
            &input.session_id,
            true,
        )
        .with_policy(&input.allowed_tools, input.read_only)
    } else {
        ServerPermission::for_session(
            execution_scope,
            &input.mode,
            &input.access,
            Arc::clone(&input.store),
            &input.session_id,
        )
    };
    let effect = gate.check(&call);
    trace_record(
        tracer,
        "permission.check",
        format!(
            "request={request_id} permission={permission} policy={policy_name} effect={effect:?} mode={} access={}",
            input.mode, input.access
        ),
        Some(json!({
            "requestId": request_id,
            "permission": permission,
            "policyTool": policy_name,
            "patterns": patterns,
            "effect": format!("{effect:?}"),
            "mode": input.mode,
            "access": input.access,
        })),
    );
    match effect {
        Effect::Allow => {
            if let Err(error) =
                reply_opencode_permission(client, &request_id, &PermissionReply::Once)
            {
                trace_record(tracer, "permission.reply_failed", error.to_string(), None);
            }
        }
        Effect::Deny => {
            let reason = if crate::agent::mode::is_plan_mode(&input.mode) {
                "fnscope plan mode blocks mutating actions"
            } else {
                "fnscope policy denies this action"
            };
            if let Err(error) = reply_opencode_permission(
                client,
                &request_id,
                &PermissionReply::Reject(Some(reason.to_owned())),
            ) {
                trace_record(tracer, "permission.reply_failed", error.to_string(), None);
            }
        }
        Effect::Ask => {
            // Approval requires an attached UI stream for this session (and
            // OpenCode watchers are not headless here yet); with none, fail
            // closed at once instead of waiting out the 600s timeout on an
            // unanswerable prompt.
            if !gate.can_prompt() {
                let reply = PermissionReply::Reject(Some("permission_unavailable".to_owned()));
                trace_record(
                    tracer,
                    "permission.unavailable",
                    format!(
                        "request={request_id} permission={permission} policy={policy_name} effect=Ask approvals=unavailable"
                    ),
                    Some(json!({
                        "requestId": request_id,
                        "permission": permission,
                        "policyTool": policy_name,
                        "mode": input.mode,
                        "access": input.access,
                    })),
                );
                if let Err(error) = reply_opencode_permission(client, &request_id, &reply) {
                    trace_record(tracer, "permission.reply_failed", error.to_string(), None);
                }
                return;
            }
            let resources = patterns
                .iter()
                .map(|pattern| pattern.trim())
                .filter(|pattern| !pattern.is_empty() && *pattern != "*")
                .map(str::to_owned)
                .collect::<Vec<_>>();
            let preview = permission_preview(&policy_name, &patterns, &args);
            emitter.emit(AgentEvent::PermissionAsked {
                call_id: request_id.clone(),
                action: policy_name.clone(),
                resources,
                preview,
            });
            let reply = permission::wait_until(
                &input.session_id,
                execution_scope,
                &request_id,
                deadline,
                &input.cancel,
            );
            let (label, feedback) = match &reply {
                PermissionReply::Once => ("once", None),
                PermissionReply::Always => ("always", None),
                PermissionReply::Reject(feedback) => ("reject", feedback.clone()),
            };
            if matches!(reply, PermissionReply::Always) {
                gate.remember(&call);
            }
            emitter.emit(AgentEvent::PermissionReplied {
                call_id: request_id.clone(),
                reply: label.to_owned(),
                feedback: feedback.clone(),
            });
            trace_record(
                tracer,
                "permission.reply",
                format!("request={request_id} reply={label}"),
                None,
            );
            if let Err(error) = reply_opencode_permission(client, &request_id, &reply) {
                trace_record(tracer, "permission.reply_failed", error.to_string(), None);
            }
        }
    }
}

/// Reads the OpenCode session id carried by a session-scoped event.
fn sse_event_session_id(event: &Value) -> Option<&str> {
    let properties = event.get("properties")?;
    properties
        .get("sessionID")
        .or_else(|| properties.pointer("/info/sessionID"))
        .or_else(|| properties.pointer("/part/sessionID"))
        .and_then(Value::as_str)
}

/// The `/event` stream is global, so only status/idle/error rows for this turn count.
fn sse_event_belongs_to_session(event: &Value, session_id: &str) -> bool {
    let event_type = event.get("type").and_then(Value::as_str).unwrap_or("");
    if !matches!(
        event_type,
        "session.status" | "session.idle" | "session.error"
    ) {
        return true;
    }
    sse_event_session_id(event).is_none_or(|id| id == session_id)
}

/// True once this turn has produced activity, so a stale idle event cannot seal it empty.
fn idle_event_can_finish(saw_busy: bool, has_new_assistant: bool, looks_complete: bool) -> bool {
    saw_busy || has_new_assistant || looks_complete
}

/// Decides when polling proves a turn is over even though `session.idle` was missed.
///
/// With live SSE require two consecutive idle polls and no running tools so a
/// transient gap between steps cannot seal the scope early. Without SSE keep the
/// historical immediate fallback.
fn poll_idle_completion_reason(
    sse_alive: bool,
    busy: bool,
    saw_busy: bool,
    looks_complete: bool,
    no_running_tools: bool,
    idle_reply_ready: bool,
    idle_polls: u32,
) -> Option<&'static str> {
    if busy {
        return None;
    }
    let ready = if sse_alive {
        idle_polls >= 2 && no_running_tools && (saw_busy || looks_complete || idle_reply_ready)
    } else {
        saw_busy || looks_complete || idle_reply_ready
    };
    if !ready {
        return None;
    }
    Some(if saw_busy {
        "session_idle"
    } else if looks_complete {
        "looks_complete"
    } else {
        "idle_with_reply"
    })
}

/// Applies one SSE event: status/idle flags, permission bridge, or canonical translation.
#[allow(clippy::too_many_arguments)]
fn handle_sse_event(
    event: &Value,
    session_id: &str,
    client: &OpenCodeClient,
    input: &OpencodeTurnInput,
    execution_scope: &str,
    deadline: Instant,
    state: &mut TurnState,
    emitter: &mut Emitter,
    handled_permissions: &mut HashSet<String>,
    saw_busy: &mut bool,
    idle_seen: &mut bool,
    tracer: Option<&Tracer>,
) {
    let event_type = event.get("type").and_then(Value::as_str).unwrap_or("");
    if !sse_event_belongs_to_session(event, session_id) {
        trace_record(
            tracer,
            "sse.ignored",
            format!("{event_type} for another session"),
            None,
        );
        return;
    }
    match event_type {
        "session.status" => {
            let status = event
                .pointer("/properties/status/type")
                .and_then(Value::as_str)
                .unwrap_or("");
            if status == "busy" {
                *saw_busy = true;
                trace_record(tracer, "sse.status", "busy", None);
            } else if status == "idle" {
                *idle_seen = true;
                trace_record(tracer, "sse.status", "idle", None);
            }
        }
        "session.idle" => {
            *idle_seen = true;
            trace_record(tracer, "sse.idle", "session.idle", None);
        }
        // OpenCode's own edit signals arrive as file events; run them through the
        // coordinator so native edits sync even without a tool part.
        "file.edited" | "file.watcher.updated" => {
            let _ = input.rescan.rescan(&input.project_scope_id, "agent");
            let path = event
                .pointer("/properties/file")
                .or_else(|| event.pointer("/properties/path"))
                .and_then(Value::as_str)
                .unwrap_or("");
            trace_record(
                tracer,
                "sse.file_changed",
                format!("{event_type} {path}"),
                None,
            );
        }
        "session.error" => {
            trace_record(
                tracer,
                "sse.error",
                clip_text(&event.to_string(), 500),
                None,
            );
            if let Some(message) = session_error_message(event) {
                state.record_error(emitter, "session.error", message);
            }
        }
        "permission.asked" | "permission.updated" | "permission.v2.asked" => {
            handle_permission_event(
                event,
                client,
                input,
                execution_scope,
                deadline,
                handled_permissions,
                emitter,
                tracer,
            );
        }
        _ => state.observe_event(session_id, event, emitter),
    }
}

/// Runs the sidecar turn: SSE events stream live, with polling as reconciliation/fallback.
fn run_sidecar_turn(
    manager: &OpencodeManager,
    input: &OpencodeTurnInput,
    emitter: &mut Emitter,
) -> anyhow::Result<(&'static str, String, TurnUsage)> {
    let tracer = emitter.tracer.clone();
    let trace = |stage: &str, message: String, data: Option<Value>| {
        if let Some(tracer) = tracer.as_deref() {
            tracer.record(stage, message, data);
        }
    };
    let started = Instant::now();
    let execution_scope = emitter.scope_id.clone();
    // Watchers always use the MCP bridge (or Code Mode when the host is in
    // Code Mode) so no CLI transport can bypass the watcher MCP policy.
    let tool_mode = if input.watcher_id.is_some() {
        if manager.tool_mode() == "code" {
            "code".to_owned()
        } else {
            "mcp".to_owned()
        }
    } else {
        manager.tool_mode()
    };
    // Code Mode is MCP-shaped: it needs no fnscope CLI binary, only the server.
    if !matches!(tool_mode.as_str(), "mcp" | "code") && resolve_fnscope_binary().is_none() {
        anyhow::bail!(
            "CLI tool mode needs the fnscope CLI, but no fnscope binary was found next to this executable or on PATH"
        );
    }
    let sidecar_key = input
        .watcher_id
        .as_deref()
        .map(|watcher_id| watcher_scope_key(&input.project_scope_id, watcher_id))
        .unwrap_or_else(|| input.project_scope_id.clone());
    let watcher_policy = input
        .watcher_id
        .as_deref()
        .map(|watcher_id| (watcher_id, input.allowed_tools.as_slice()));
    let sidecar = manager
        .ensure_sidecar(
            &sidecar_key,
            &input.project_scope_id,
            &input.root,
            &input.mcp_base_url,
            input.provider.as_ref(),
            &tool_mode,
            &input.mode,
            &input.access,
            Some(input.store.path()),
            watcher_policy,
        )
        .map_err(sidecar_unavailable)?;
    let client = OpenCodeClient::new(sidecar.base_url.clone());
    if let Ok((status, catalog)) = client.get_json("/provider") {
        if status == 200 {
            manager.set_provider_catalog(catalog);
        }
    }
    // The server TurnController owns the conversation lease, so this OpenCode
    // session never receives overlapping prompts from two fnscope turns. Do not
    // call ensure_session/run_sidecar_turn without that conversation lease.
    let session_id = ensure_session(
        &client,
        &input.store,
        &input.session_id,
        &format!("fnscope {}", input.project_scope_id),
        &input.root,
        opencode_engine_id(&tool_mode),
        tracer.as_deref(),
    )
    .map_err(sidecar_unavailable)?;
    let baseline = client
        .message_ids(&session_id)
        .map_err(sidecar_unavailable)?;
    trace(
        "turn.baseline",
        format!("session={session_id} existingMessages={}", baseline.len()),
        Some(json!({ "opencodeSessionId": session_id, "existingMessages": baseline.len() })),
    );
    let prompt = compose_prompt(&input.context, &input.question, &input.mode, &tool_mode);
    let prompt_model = manager.settings.model.clone().or_else(|| {
        let provider = input.provider.as_ref()?;
        if let Some((provider_id, model_id)) = provider.native_model() {
            return Some((provider_id.to_owned(), model_id.to_owned()));
        }
        (!provider.model.trim().is_empty())
            .then(|| ("fnscope".to_owned(), provider.model.trim().to_owned()))
    });
    let body = sidecar_prompt_body(
        &prompt,
        &input.mode,
        &manager.settings.agent,
        prompt_model
            .as_ref()
            .map(|(provider, model)| (provider.as_str(), model.as_str())),
        input.thinking.as_deref(),
        &tool_mode,
    );
    trace(
        "prompt.send",
        format!(
            "chars={} agent={} model={}",
            prompt.chars().count(),
            manager.settings.agent,
            prompt_model
                .as_ref()
                .map(|(provider, model)| format!("{provider}/{model}"))
                .unwrap_or_else(|| "default".to_owned())
        ),
        Some(json!({
            "opencodeSessionId": session_id,
            "promptChars": prompt.chars().count(),
            "agent": manager.settings.agent,
            "model": prompt_model,
            "providerBaseUrl": input.provider.as_ref().map(|provider| provider.base_url.clone()),
            "providerKeySet": input.provider.as_ref().and_then(|provider| provider.api_key.as_ref()).is_some(),
        })),
    );
    // Start the event stream before prompting so very fast providers cannot emit their
    // first reasoning deltas before the listener exists.
    let mut sse_stop: Option<SseStream> = None;
    let mut sse_receiver: Option<mpsc::Receiver<Value>> = None;
    match spawn_sse_reader(&sidecar.base_url, tracer.clone()) {
        Ok((stop, receiver)) => {
            sse_stop = Some(stop);
            sse_receiver = Some(receiver);
            trace(
                "sse.connected",
                "subscribed to /event stream".to_owned(),
                None,
            );
        }
        Err(error) => {
            trace(
                "sse.fallback",
                format!("event stream unavailable; polling: {error}"),
                None,
            );
        }
    }
    let (status, response) =
        client.post_json(&format!("/session/{session_id}/prompt_async"), &body)?;
    if status >= 400 {
        if let Some(stop) = sse_stop.as_mut() {
            stop.stop();
        }
        let body_text = response.get("text").cloned().unwrap_or(response);
        trace(
            "prompt.failed",
            format!("HTTP {status} after {}ms", started.elapsed().as_millis()),
            Some(json!({ "status": status, "body": clip_text(&body_text.to_string(), 1000) })),
        );
        anyhow::bail!("OpenCode prompt failed (HTTP {status}): {body_text}");
    }
    trace(
        "prompt.accepted",
        format!("HTTP {status} after {}ms", started.elapsed().as_millis()),
        Some(json!({ "status": status })),
    );
    let mut state = TurnState::new(baseline)
        .with_rescan(Arc::clone(&input.rescan), input.project_scope_id.clone());
    let deadline = Instant::now() + TURN_TIMEOUT;
    let mut saw_busy = false;
    let mut idle_seen = false;
    let mut idle_polls = 0u32;
    let mut first_assistant_seen: Option<Instant> = None;
    let mut poll_count = 0u32;
    let mut last_fingerprint = String::new();
    let mut handled_permissions: HashSet<String> = HashSet::new();
    let mut sse_alive = sse_receiver.is_some();
    let mut next_reconcile = Instant::now();
    let end_reason;
    loop {
        if input.cancel.is_cancelled() {
            trace(
                "turn.cancel",
                format!("cancelled during turn loop {poll_count}"),
                None,
            );
            let _ = client.abort(&session_id);
            // Cascade: a cancelled orchestrator must not leave children burning tokens.
            for (child_id, row_id) in &state.child_rows {
                let _ = client.abort(child_id);
                let _ = input.store.update_agent_session(
                    &input.project_scope_id,
                    row_id,
                    Some("cancelled"),
                    None,
                    None,
                    None,
                );
            }
            if let Some(stop) = sse_stop.as_mut() {
                stop.stop();
            }
            end_reason = "cancelled";
            break;
        }
        if !sidecar.is_alive() {
            let tail = sidecar.log_tail();
            let message = sidecar_exited_error(&tail);
            trace(
                "turn.sidecar_exited",
                clip_text(&message, 500),
                Some(json!({ "sidecarLogTail": clip_text(&tail, 1200) })),
            );
            state.record_error(emitter, "sidecar.exit", message);
            if let Some(stop) = sse_stop.as_mut() {
                stop.stop();
            }
            end_reason = "sidecar_exited";
            break;
        }
        if Instant::now() >= deadline {
            let tail = sidecar.log_tail();
            trace(
                "turn.timeout",
                format!("timed out during turn loop {poll_count}"),
                Some(json!({ "sidecarLogTail": clip_text(&tail, 1200) })),
            );
            let _ = client.abort(&session_id);
            if let Some(stop) = sse_stop.as_mut() {
                stop.stop();
            }
            trace(
                "turn.polls",
                format!(
                    "polls={poll_count} elapsedMs={}",
                    started.elapsed().as_millis()
                ),
                None,
            );
            return Ok(("error", timeout_error(&tail), state.turn_usage()));
        }

        // Drain SSE events immediately; every part delta becomes a canonical event now.
        if let Some(receiver) = sse_receiver.as_ref() {
            let wait = if sse_alive {
                Duration::from_millis(50)
            } else {
                Duration::from_millis(10)
            };
            match receiver.recv_timeout(wait) {
                Ok(event) => {
                    let mut batch = vec![event];
                    while let Ok(next) = receiver.try_recv() {
                        batch.push(next);
                        if batch.len() >= 64 {
                            break;
                        }
                    }
                    for event in batch {
                        handle_sse_event(
                            &event,
                            &session_id,
                            &client,
                            input,
                            &execution_scope,
                            deadline,
                            &mut state,
                            emitter,
                            &mut handled_permissions,
                            &mut saw_busy,
                            &mut idle_seen,
                            tracer.as_deref(),
                        );
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    if sse_alive {
                        sse_alive = false;
                        trace(
                            "sse.disconnected",
                            "event stream ended; falling back to polling".to_owned(),
                            None,
                        );
                    }
                }
            }
        } else {
            std::thread::sleep(Duration::from_millis(40));
        }

        // The idle event is authoritative once this turn actually started; a late
        // idle from the previous aborted turn must not seal an empty new turn.
        if idle_seen {
            if idle_event_can_finish(saw_busy, state.has_new_assistant(), state.looks_complete()) {
                if let Ok(messages) = client.messages(&session_id) {
                    state.observe_messages(&messages, emitter);
                }
                if let Ok(todos) = client.todos(&session_id) {
                    state.observe_todos(&todos, emitter);
                }
                trace(
                    "turn.idle_event",
                    format!("session.idle after {}ms", started.elapsed().as_millis()),
                    None,
                );
                end_reason = "session_idle";
                break;
            }
            idle_seen = false;
            trace(
                "turn.idle_ignored",
                "ignored idle before this turn produced activity".to_owned(),
                None,
            );
        }

        // Polling is throttled reconciliation while SSE works, and the primary loop on fallback.
        if Instant::now() >= next_reconcile {
            next_reconcile = Instant::now()
                + if sse_alive {
                    RECONCILE_INTERVAL
                } else {
                    POLL_INTERVAL
                };
            let messages = match client.messages(&session_id) {
                Ok(messages) => messages,
                Err(error) => {
                    if sse_alive {
                        trace(
                            "messages.reconcile_failed",
                            clip_text(&error.to_string(), 400),
                            None,
                        );
                        Vec::new()
                    } else {
                        let tail = sidecar.log_tail();
                        trace(
                            "messages.failed",
                            clip_text(&error.to_string(), 400),
                            Some(json!({
                                "error": error.to_string(),
                                "sidecarLogTail": clip_text(&tail, 2000),
                            })),
                        );
                        return Err(if is_retryable_sidecar_error(&error) {
                            sidecar_unavailable(format!(
                                "OpenCode messages failed: {error}; sidecar log: {tail}"
                            ))
                        } else {
                            anyhow::anyhow!(
                                "OpenCode messages failed: {error}; sidecar log: {}",
                                tail
                            )
                        });
                    }
                }
            };
            state.observe_messages(&messages, emitter);
            if state.has_new_assistant() && first_assistant_seen.is_none() {
                first_assistant_seen = Some(Instant::now());
            }
            poll_count += 1;
            let mut todo_count = state.tasks.len();
            if !sse_alive || poll_count % 2 == 0 {
                if let Ok(todos) = client.todos(&session_id) {
                    todo_count = todos.len();
                    state.observe_todos(&todos, emitter);
                }
            }
            let busy = client
                .session_busy(&session_id)
                .unwrap_or(saw_busy || sse_alive);
            let fingerprint = snapshot_fingerprint(&messages, busy, todo_count);
            if fingerprint != last_fingerprint {
                last_fingerprint = fingerprint.clone();
                trace(
                    "poll.change",
                    clip_text(
                        &format!(
                            "poll {poll_count} {}ms {fingerprint}",
                            started.elapsed().as_millis()
                        ),
                        400,
                    ),
                    Some(json!({
                        "poll": poll_count,
                        "elapsedMs": started.elapsed().as_millis(),
                        "fingerprint": fingerprint,
                    })),
                );
            }
            if busy {
                saw_busy = true;
                idle_polls = 0;
            } else {
                idle_polls = idle_polls.saturating_add(1);
                let idle_reply_ready = state.has_new_assistant()
                    && state.no_running_tools()
                    && !state.final_answer().trim().is_empty()
                    && first_assistant_seen
                        .is_some_and(|seen| seen.elapsed() >= Duration::from_millis(800));
                if let Some(reason) = poll_idle_completion_reason(
                    sse_alive,
                    busy,
                    saw_busy,
                    state.looks_complete(),
                    state.no_running_tools(),
                    idle_reply_ready,
                    idle_polls,
                ) {
                    trace(
                        "turn.idle_poll",
                        format!("poll proved idle after {idle_polls} checks"),
                        None,
                    );
                    end_reason = reason;
                    break;
                }
            }
        }
    }
    if let Some(stop) = sse_stop.as_mut() {
        stop.stop();
    }
    trace(
        "turn.polls",
        format!(
            "polls={poll_count} sawBusy={saw_busy} sse={sse_alive} idlePolls={idle_polls} end={end_reason} elapsedMs={}",
            started.elapsed().as_millis()
        ),
        Some(json!({
            "polls": poll_count,
            "sawBusy": saw_busy,
            "sse": sse_alive,
            "idlePolls": idle_polls,
            "endReason": end_reason,
            "elapsedMs": started.elapsed().as_millis(),
        })),
    );

    let partial_answer = state.final_answer();
    let (reason, answer, error_message) =
        finalize_turn_outcome(end_reason, &partial_answer, || {
            let final_messages = if state.error.is_some() {
                Vec::new()
            } else {
                match client.messages(&session_id) {
                    Ok(messages) => messages,
                    Err(error) => {
                        trace(
                            "messages.final_failed",
                            clip_text(&error.to_string(), 400),
                            Some(json!({ "error": error.to_string() })),
                        );
                        Vec::new()
                    }
                }
            };
            state.observe_messages(&final_messages, emitter);
            if state.error.is_none() {
                match client.todos(&session_id) {
                    Ok(todos) => state.observe_todos(&todos, emitter),
                    Err(error) => trace(
                        "todos.final_failed",
                        clip_text(&error.to_string(), 400),
                        None,
                    ),
                }
            }
            let answer = state.finish(emitter);
            trace(
                "turn.finalize",
                format!(
                    "messages={} tasks={} answerChars={}",
                    final_messages.len(),
                    state.tasks.len(),
                    answer.chars().count()
                ),
                None,
            );
            (answer, state.error.clone())
        });
    if let Some(message) = error_message.as_deref() {
        trace(
            "turn.error_outcome",
            clip_text(message, 500),
            Some(json!({ "reason": reason, "error": message })),
        );
    }
    let usage = state.turn_usage();
    Ok((reason, answer, usage))
}

/// Maps the loop's terminal state to the sealed scope reason.
///
/// A cancelled turn never runs final reconciliation or emits a final reply, but
/// keeps the answer text already observed so the interrupted message stays visible.
/// Provider failures arrive asynchronously (`session.error`, `message.info.error`,
/// `step-finish` reason or sidecar exit); the first recorded one wins, and an
/// idle turn with no answer and no recorded failure still seals as an error so
/// the UI never shows a silent successful blank turn.
fn finalize_turn_outcome<F>(
    end_reason: &'static str,
    partial_answer: &str,
    finalize: F,
) -> (&'static str, String, Option<String>)
where
    F: FnOnce() -> (String, Option<String>),
{
    if end_reason == "cancelled" {
        ("cancelled", partial_answer.to_owned(), None)
    } else {
        let (answer, error) = finalize();
        resolve_turn_outcome(end_reason, partial_answer, &answer, error.as_deref())
    }
}

/// Builds the OpenCode prompt request with fnscope's shared system guidance.
fn sidecar_prompt_body(
    prompt: &str,
    mode: &str,
    agent: &str,
    model: Option<(&str, &str)>,
    thinking: Option<&str>,
    tool_mode: &str,
) -> Value {
    let mut body = json!({
        "parts": [{ "type": "text", "text": prompt }],
        "agent": agent,
        "system": crate::agent::guidance::native_guidance_for(
            mode,
            true,
            crate::agent::guidance::ToolMode::from_setting(tool_mode),
        ),
    });
    if let Some((provider, model)) = model {
        body["model"] = json!({ "providerID": provider, "modelID": model });
    }
    if let Some(variant) = thinking
        .map(crate::agent::curated::normalize_thinking)
        .filter(|variant| !variant.is_empty() && variant != "default")
    {
        body["variant"] = json!(variant);
    }
    body
}

/// Builds the prompt sent to OpenCode with project context and fnscope guidance.
fn compose_prompt(context: &str, question: &str, mode: &str, tool_mode: &str) -> String {
    let mut prompt = String::new();
    if !context.trim().is_empty() {
        prompt.push_str(context.trim());
        prompt.push_str("\n\n---\n");
    }
    match tool_mode {
        "cli" => prompt.push_str(
            "You are running inside fnscope with CLI tool mode active. MCP tooling is \
             intentionally disabled in this session: use the `fnscope` CLI through your \
             shell for project state - workspace files, blueprint schemas and drafts, graph \
             search, function invocation, goals and code generation.\n",
        ),
        "both" => prompt.push_str(
            "You are running inside fnscope with both the `fnscope_*` MCP tools and the \
             `fnscope` CLI available. Use one transport consistently per task: project \
             state covers workspace files, blueprint schemas and drafts, graph search, \
             function invocation and code generation.\n",
        ),
        "code" => prompt.push_str(
            "You are running inside fnscope with Code Mode active. The only fnscope tool \
             available is `code.run`: write ONE JavaScript (or TypeScript) script that chains \
             `await fnscope.<namespace>.<tool>(args)` calls and returns a concise summary. \
             Use `await fnscope.describe(name)` before unfamiliar calls; the script has no \
             filesystem or network imports.\n",
        ),
        _ => prompt.push_str(
            "You are running inside fnscope through the `fnscope` MCP server. \
             Use the `fnscope_*` MCP tools for project state: workspace files, blueprint \
             schemas and drafts, graph search, function invocation and code generation. \
             Prefer them over duplicating state. Run shells through `fnscope_terminal_run` (not native bash); use `background: true` for long jobs.\n",
        ),
    }
    if crate::agent::mode::is_plan_mode(mode) {
        prompt.push_str("Mode: plan. Inspect and explain; do not mutate the project.\n");
    } else {
        prompt.push_str("Mode: build. You may edit the project when the request needs it.\n");
    }
    prompt.push_str("\nUser request:\n");
    prompt.push_str(question.trim());
    prompt
}

#[cfg(test)]
#[path = "opencode_error_tests.rs"]
mod error_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_store(label: &str) -> (PathBuf, Store) {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root = env::temp_dir().join(format!(
            "fnscope-opencode-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&root).expect("temp dir");
        let store = Store::open(root.join("fnscope.db")).expect("store");
        (root, store)
    }

    fn assistant_message(id: &str, parts: Vec<Value>) -> Value {
        json!({
            "info": { "id": id, "role": "assistant", "sessionID": "ses_test" },
            "parts": parts,
        })
    }
    #[test]
    fn thought_summary_strips_markdown_and_clips() {
        let summary = summarize_thought("\n**Planning**\n\nThe user asked for a schema.");
        assert_eq!(summary, "Planning");
        let clipped = summarize_thought(&"word ".repeat(80));
        assert!(clipped.chars().count() <= 160);
        assert!(clipped.ends_with('…'));
    }
    #[test]
    fn mutating_tool_names_are_classified() {
        let empty = json!({});
        assert!(tool_is_mutating("fnscope_workspace_write_file", &empty));
        assert!(tool_is_mutating("fnscope_blueprint_upsertSchema", &empty));
        // Canonical dotted names from the REST dispatcher classify the same way.
        assert!(tool_is_mutating("workspace.write_file", &empty));
        assert!(tool_is_mutating("blueprint.upsertSchema", &empty));
        assert!(tool_is_mutating("terminal.run", &empty));
        assert!(tool_is_mutating(
            "workspace.generateCode",
            &json!({ "dryRun": false })
        ));
        assert!(!tool_is_mutating(
            "workspace.generateCode",
            &json!({ "dryRun": true })
        ));
        assert!(!tool_is_mutating("workspace.read_file", &empty));
        assert!(!tool_is_mutating("goal.get", &empty));
        assert!(tool_is_mutating(
            "fnscope_workspace_generateCode",
            &json!({ "dryRun": false })
        ));
        assert!(!tool_is_mutating(
            "fnscope_workspace_generateCode",
            &json!({ "dryRun": true })
        ));
        assert!(!tool_is_mutating("fnscope_workspace_read_file", &empty));
        assert!(!tool_is_mutating("fnscope_todo_write", &empty));
        assert!(!tool_is_mutating(
            "fnscope_workspace_searchFunctions",
            &empty
        ));
        // These change project state even though some look read-only.
        for name in [
            "annotation.note",
            "annotation.setStatus",
            "annotation.reply",
            "annotation.markInProgress",
            "terminal.send",
            "workspace.applyFix",
        ] {
            assert!(tool_is_mutating(name, &empty), "{name} must be mutating");
            let underscored = name.replace('.', "_");
            assert!(
                tool_is_mutating(&format!("fnscope_{underscored}"), &empty),
                "fnscope_{underscored} must be mutating"
            );
        }
        // A flow runs arbitrary steps and a task delegates to a sub-agent; a
        // live invoke runs project code while a simulated one does not.
        assert!(tool_is_mutating("flow.run", &empty));
        assert!(tool_is_mutating("task", &empty));
        assert!(tool_is_mutating("workspace.invokeFn", &empty));
        assert!(!tool_is_mutating(
            "workspace.invokeFn",
            &json!({ "live": false })
        ));
    }
    #[test]
    fn every_mutating_catalog_tool_asks_in_the_opencode_permission_config() {
        let config = opencode_permission_config("mcp");
        for spec in crate::agent::catalog::tools() {
            if !crate::agent::catalog::is_mutating(&spec.name) {
                continue;
            }
            let key = format!("fnscope_{}", spec.name.replace('.', "_"));
            assert_eq!(
                config.get(&key).and_then(Value::as_str),
                Some("ask"),
                "{key} must ask, not fall back to `*: allow`"
            );
        }
        // Native risky tools stay asked; native bash is denied so fnscope_terminal_run owns shells.
        for native in ["bash", "edit", "write", "patch", "webfetch", "task"] {
            assert_eq!(
                config.get(native).and_then(Value::as_str),
                Some(if native == "bash" { "deny" } else { "ask" }),
                "{native}"
            );
        }
    }

    #[test]
    fn prefixed_mcp_tools_map_to_catalog_names_and_labels() {
        assert_eq!(
            canonical_tool_name("fnscope_workspace_write_file"),
            "workspace.write_file"
        );
        assert_eq!(
            canonical_tool_name("fnscope_blueprint_upsertSchema"),
            "blueprint.upsertSchema"
        );
        assert_eq!(canonical_tool_name("ui_switchView"), "ui.switchView");
        assert_eq!(canonical_tool_name("app_navigate"), "app.navigate");
        assert_eq!(
            canonical_tool_name("fnscope_annotation_note"),
            "annotation.note"
        );
        assert_eq!(
            canonical_tool_name("fnscope_annotation_setStatus"),
            "annotation.setStatus"
        );
        assert_eq!(canonical_tool_name("bash"), "bash");
        let label = tool_action_label(
            "fnscope_workspace_write_file",
            &json!({ "path": "src/app.ts", "content": "export const a = 1;\n" }),
        );
        assert!(label.contains("src/app.ts"), "{label}");
        let shell = tool_action_label("bash", &json!({ "command": "  npm   test  " }));
        assert_eq!(shell, "Shell  npm test");
    }

    #[test]
    fn tool_observation_is_unwrapped_for_the_ui() {
        let state = json!({
            "status": "completed",
            "title": "workspace.write_file",
            "output": json!({
                "ok": true,
                "tool": "workspace.write_file",
                "summary": "Wrote src/app.ts",
                "data": { "path": "src/app.ts", "linesAdded": 2, "linesRemoved": 0, "diff": "+ a\n+ b" },
                "content": [{ "type": "text", "text": "ignored" }]
            })
            .to_string(),
        });
        let parsed = parsed_tool_output(&state).expect("parsed");
        assert_eq!(
            tool_summary("fnscope_workspace_write_file", &state, Some(&parsed)),
            "Wrote src/app.ts"
        );
        let output = observation_output(
            "fnscope_workspace_write_file",
            &json!({}),
            Some(&parsed),
            &state,
        )
        .expect("output");
        let value: Value = serde_json::from_str(&output).expect("json output");
        assert_eq!(value["path"], "src/app.ts");
        assert_eq!(value["linesAdded"], 2);
        assert!(tool_error_text(
            "fnscope_workspace_read_file",
            &json!({ "error": "{\"error\":{\"message\":\"missing file\"}}" })
        )
        .contains("missing file"));
    }

    #[test]
    fn native_opencode_tools_emit_structured_file_shell_and_search_observations() {
        let edit_state = json!({
            "status": "completed",
            "title": "src/app.ts",
            "metadata": {
                "filepath": "src/app.ts",
                "diff": "@@ -1,2 +1,2 @@\n-const a = 1;\n+const a = 2;\n",
                "exists": true
            }
        });
        let output = observation_output(
            "edit",
            &json!({ "filePath": "src/app.ts" }),
            None,
            &edit_state,
        )
        .expect("edit output");
        let value: Value = serde_json::from_str(&output).expect("edit json");
        assert_eq!(value["path"], "src/app.ts");
        assert_eq!(value["linesAdded"], 1);
        assert_eq!(value["linesRemoved"], 1);
        assert_eq!(value["created"], false);
        let write_state = json!({
            "status": "completed",
            "metadata": { "filepath": "src/new.ts", "exists": false }
        });
        let output = observation_output(
            "write",
            &json!({ "filePath": "src/new.ts", "content": "a\nb" }),
            None,
            &write_state,
        )
        .expect("write output");
        let value: Value = serde_json::from_str(&output).expect("write json");
        assert_eq!(value["created"], true);
        assert_eq!(value["linesAdded"], 2);
        assert_eq!(value["linesRemoved"], 0);

        let bash_state = json!({
            "status": "completed",
            "metadata": { "exit": 1, "output": "Invalid regex syntax" },
            "output": "Invalid regex syntax"
        });
        let output = observation_output(
            "bash",
            &json!({ "command": "Select-String -Pattern \"[\"" }),
            None,
            &bash_state,
        )
        .expect("bash output");
        let value: Value = serde_json::from_str(&output).expect("bash json");
        assert_eq!(value["command"], "Select-String -Pattern \"[\"");
        assert_eq!(value["exitCode"], 1);
        assert_eq!(value["output"], "Invalid regex syntax");
        assert_eq!(value["shellId"], "");

        let grep_state = json!({
            "status": "completed",
            "output": "src/a.ts:12:export function a\nsrc/b.ts:3:4:export function ab\nnot a match\n"
        });
        let output = observation_output(
            "grep",
            &json!({ "pattern": "export function", "path": "src", "include": "*.ts" }),
            None,
            &grep_state,
        )
        .expect("grep output");
        let value: Value = serde_json::from_str(&output).expect("grep json");
        assert_eq!(value["pattern"], "export function");
        assert_eq!(value["scope"], "src");
        assert_eq!(value["glob"], "*.ts");
        assert_eq!(value["matches"].as_array().map(Vec::len), Some(2));
        assert_eq!(value["matches"][1]["text"], "export function ab");

        assert_eq!(
            tool_action_label(
                "read",
                &json!({ "filePath": "src/a.ts", "offset": 10, "limit": 20 })
            ),
            "Read  src/a.ts offset=10 limit=20"
        );
        assert_eq!(
            tool_action_label("edit", &json!({ "filePath": "src/a.ts" })),
            "Edit  src/a.ts"
        );
        assert_eq!(
            tool_action_label("write", &json!({ "filePath": "src/a.ts" })),
            "Write  src/a.ts"
        );
        assert_eq!(
            tool_action_label("grep", &json!({ "pattern": "appendAudit" })),
            "Grep  appendAudit"
        );
    }

    #[test]
    fn todo_write_observation_updates_the_task_list() {
        let parsed = json!({ "data": { "tasks": [
            { "id": "t1", "title": "Create schemas", "status": "completed" },
            { "id": "t2", "title": "Write code", "status": "in_progress" }
        ] } });
        let tasks = tasks_from_tool_output(Some(&parsed)).expect("tasks");
        assert_eq!(tasks.len(), 2);
        assert_eq!(tasks[0].status, "completed");
        assert_eq!(tasks[1].title, "Write code");
        assert!(tasks_from_tool_output(Some(&json!({ "data": {} }))).is_none());
    }

    #[test]
    fn steps_without_reasoning_do_not_fake_a_thought_row() {
        let (root, store) = temp_store("no-thought");
        let store = Arc::new(store);
        let session = store
            .get_or_create_assistant_session(&root.to_string_lossy())
            .expect("session");
        store
            .open_agent_scope("s1", &session.id, 1, None, "build", "Execution Scope")
            .expect("scope");
        let mut emitter = Emitter::new(Arc::clone(&store), session.id.clone(), "s1".to_owned());
        let mut state = TurnState::new(HashSet::new());
        let message = assistant_message(
            "msg_a",
            vec![
                json!({
                    "id": "p1", "type": "tool", "tool": "fnscope_workspace_list_dir",
                    "callID": "call_1",
                    "state": { "status": "completed", "input": { "path": "." }, "output": "{\"summary\":\"Listed .\"}" }
                }),
                json!({ "id": "p2", "type": "step-finish", "reason": "stop" }),
            ],
        );
        state.observe_messages(&[message], &mut emitter);
        state.finish(&mut emitter);
        let kinds = store
            .list_agent_events(&session.id, "s1", 0)
            .expect("events")
            .into_iter()
            .map(|event| event.kind)
            .collect::<Vec<_>>();
        assert!(!kinds.iter().any(|kind| kind == "ThoughtStarted"));
        assert!(!kinds.iter().any(|kind| kind == "ThoughtCompleted"));
        assert!(kinds.iter().any(|kind| kind == "StepStarted"));
        assert!(kinds.iter().any(|kind| kind == "Observation"));
    }

    #[test]
    fn prompt_request_carries_shared_native_guidance() {
        let body = sidecar_prompt_body(
            "User request",
            "plan",
            "build",
            Some(("fnscope", "model-x")),
            Some("high"),
            "mcp",
        );
        let system = body["system"].as_str().expect("system guidance");
        assert!(system.contains("fnscope runtime rules"));
        assert!(system.contains("blueprint.upsertDraft"));
        assert!(system.contains("Mode: plan"));
        assert_eq!(body["agent"], "build");
        assert_eq!(body["model"]["providerID"], "fnscope");
        assert_eq!(body["model"]["modelID"], "model-x");
        assert_eq!(body["variant"], "high");
        assert_eq!(body["parts"][0]["text"], "User request");
        let default = sidecar_prompt_body("x", "build", "build", None, Some("default"), "mcp");
        assert!(default.get("variant").is_none());
    }

    #[test]
    fn sse_session_events_ignore_other_sessions() {
        let status = json!({
            "type": "session.status",
            "properties": { "sessionID": "ses_child", "status": { "type": "idle" } }
        });
        assert!(sse_event_belongs_to_session(
            &json!({
                "type": "session.status",
                "properties": { "sessionID": "ses_parent", "status": { "type": "busy" } }
            }),
            "ses_parent"
        ));
        assert!(sse_event_belongs_to_session(
            &json!({ "type": "session.idle", "properties": {} }),
            "ses_parent"
        ));
        assert!(!sse_event_belongs_to_session(&status, "ses_parent"));
        assert!(!sse_event_belongs_to_session(
            &json!({ "type": "session.idle", "properties": { "sessionID": "ses_child" } }),
            "ses_parent"
        ));
        assert!(sse_event_belongs_to_session(
            &json!({ "type": "message.updated", "properties": { "sessionID": "ses_child" } }),
            "ses_parent"
        ));
    }

    #[test]
    fn stale_idle_needs_activity_before_sealing() {
        assert!(!idle_event_can_finish(false, false, false));
        assert!(idle_event_can_finish(true, false, false));
        assert!(idle_event_can_finish(false, true, false));
        assert!(idle_event_can_finish(false, false, true));
    }

    #[test]
    fn poll_fallback_finishes_idle_turns_with_live_sse() {
        assert_eq!(
            poll_idle_completion_reason(true, false, true, false, false, false, 2),
            None,
            "running tools keep the turn open"
        );
        assert_eq!(
            poll_idle_completion_reason(true, false, true, false, true, false, 1),
            None,
            "one idle sample is not enough"
        );
        assert_eq!(
            poll_idle_completion_reason(true, false, true, false, true, false, 2),
            Some("session_idle")
        );
        assert_eq!(
            poll_idle_completion_reason(true, false, false, true, true, false, 2),
            Some("looks_complete")
        );
        assert_eq!(
            poll_idle_completion_reason(true, false, false, false, true, true, 2),
            Some("idle_with_reply")
        );
        assert_eq!(
            poll_idle_completion_reason(false, false, true, false, false, false, 1),
            Some("session_idle"),
            "poll-only fallback keeps its historical behavior"
        );
        assert_eq!(
            poll_idle_completion_reason(true, true, true, true, true, true, 5),
            None,
            "a busy poll resets idle completion"
        );
    }

    #[test]
    fn cancelled_turn_skips_finalization_and_final_reply_but_keeps_partial_output() {
        let mut finalized = false;
        let (reason, answer, error) = finalize_turn_outcome("cancelled", "Partial answer.", || {
            finalized = true;
            ("unexpected".to_owned(), None)
        });
        assert_eq!(reason, "cancelled");
        assert_eq!(answer, "Partial answer.");
        assert!(error.is_none());
        assert!(!finalized);
        let (reason, answer, error) =
            finalize_turn_outcome("session_idle", "partial", || ("done".to_owned(), None));
        assert_eq!(reason, "final");
        assert_eq!(answer, "done");
        assert!(error.is_none());
        let (reason, answer, error) = finalize_turn_outcome("session_idle", "", || {
            (String::new(), Some("Quota exceeded".to_owned()))
        });
        assert_eq!(reason, "error");
        assert_eq!(answer, "Quota exceeded");
        assert_eq!(error.as_deref(), Some("Quota exceeded"));
    }

    #[test]
    fn permission_helpers_canonicalize_preview_and_tolerate_404() {
        assert!(is_benign_permission_reply_status(404));
        assert!(!is_benign_permission_reply_status(500));
        let generate = permission_preview(
            "workspace.generateCode",
            &["*".to_owned()],
            &json!({ "dryRun": false }),
        );
        assert!(generate.contains("workspace.generateCode"), "{generate}");
        assert!(!generate.contains("fnscope_"), "{generate}");
        let shell = permission_preview("terminal.run", &[], &json!({ "command": "python -c 1" }));
        assert!(shell.contains("python -c 1"), "{shell}");
    }

    #[test]
    fn pending_tool_is_queued_then_started_when_running() {
        let (root, store) = temp_store("tool-lifecycle");
        let store = Arc::new(store);
        let session = store
            .get_or_create_assistant_session(&root.to_string_lossy())
            .expect("session");
        store
            .open_agent_scope("s1", &session.id, 1, None, "build", "Execution Scope")
            .expect("scope");
        let mut emitter = Emitter::new(Arc::clone(&store), session.id.clone(), "s1".to_owned());
        let mut state = TurnState::new(HashSet::new());
        let tool = |status: &str, output: Option<&str>| {
            let mut tool_state = json!({
                "status": status,
                "input": { "path": "app/main.py", "content": "print(1)\n" }
            });
            if let Some(output) = output {
                tool_state["output"] = json!(output);
                tool_state["time"] = json!({ "start": 1000, "end": 1042 });
            }
            json!({
                "id": "p_tool", "type": "tool", "tool": "fnscope_workspace_write_file",
                "callID": "call_tool", "state": tool_state
            })
        };
        state.observe_messages(
            &[assistant_message("msg_tool", vec![tool("pending", None)])],
            &mut emitter,
        );
        let kinds = |store: &Store| -> Vec<String> {
            store
                .list_agent_events(&session.id, "s1", 0)
                .expect("events")
                .into_iter()
                .map(|event| event.kind)
                .collect()
        };
        let pending = kinds(&store);
        assert_eq!(
            pending
                .iter()
                .filter(|kind| *kind == "ActionProposed")
                .count(),
            1
        );
        assert_eq!(
            pending
                .iter()
                .filter(|kind| *kind == "ActionStarted")
                .count(),
            0
        );

        state.observe_messages(
            &[assistant_message("msg_tool", vec![tool("running", None)])],
            &mut emitter,
        );
        let running = kinds(&store);
        assert_eq!(
            running
                .iter()
                .filter(|kind| *kind == "ActionProposed")
                .count(),
            1
        );
        assert_eq!(
            running
                .iter()
                .filter(|kind| *kind == "ActionStarted")
                .count(),
            1
        );

        state.observe_messages(
            &[assistant_message(
                "msg_tool",
                vec![
                    tool("completed", Some("{\"summary\":\"wrote app/main.py\",\"data\":{\"path\":\"app/main.py\"}}")),
                    json!({ "id": "p_finish", "type": "step-finish", "reason": "tool-calls" }),
                ],
            )],
            &mut emitter,
        );
        let done = kinds(&store);
        assert_eq!(
            done.iter().filter(|kind| *kind == "ActionStarted").count(),
            1
        );
        assert_eq!(done.iter().filter(|kind| *kind == "Observation").count(), 1);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn completed_text_flushes_interim_before_tool_work() {
        let (root, store) = temp_store("interim");
        let store = Arc::new(store);
        let session = store
            .get_or_create_assistant_session(&root.to_string_lossy())
            .expect("session");
        store
            .open_agent_scope("s1", &session.id, 1, None, "build", "Execution Scope")
            .expect("scope");
        let mut emitter = Emitter::new(Arc::clone(&store), session.id.clone(), "s1".to_owned());
        let mut state = TurnState::new(HashSet::new());
        let message = assistant_message(
            "msg_interim",
            vec![
                json!({ "id": "p_text", "type": "text", "text": "Writing the file now." }),
                json!({
                    "id": "p_tool", "type": "tool", "tool": "fnscope_workspace_write_file",
                    "callID": "call_tool",
                    "state": { "status": "pending", "input": { "path": "app/main.py" } }
                }),
                json!({ "id": "p_finish", "type": "step-finish", "reason": "tool-calls" }),
            ],
        );
        state.observe_messages(&[message], &mut emitter);
        let events = store
            .list_agent_events(&session.id, "s1", 0)
            .expect("events");
        let interim: Vec<_> = events
            .iter()
            .filter(|event| event.kind == "InterimMessage")
            .collect();
        assert_eq!(interim.len(), 1);
        let payload: Value = serde_json::from_str(&interim[0].payload_json).expect("payload");
        assert_eq!(payload["content"], "Writing the file now.");
        let interim_seq = interim[0].seq;
        let proposed = events
            .iter()
            .find(|event| event.kind == "ActionProposed")
            .expect("proposal");
        assert!(interim_seq < proposed.seq);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn snapshot_fingerprint_tracks_tool_status_busy_and_tasks() {
        let message = assistant_message(
            "msg_a",
            vec![json!({
                "type": "tool",
                "tool": "fnscope_workspace_read_file",
                "state": { "status": "running" }
            })],
        );
        let running = snapshot_fingerprint(&[message.clone()], true, 0);
        assert!(running.contains("busy=true"), "{running}");
        assert!(
            running.contains("fnscope_workspace_read_file:running"),
            "{running}"
        );
        let idle = snapshot_fingerprint(&[message], false, 2);
        assert!(idle.contains("busy=false"), "{idle}");
        assert!(idle.contains("tasks=2"), "{idle}");
        assert_ne!(running, idle);
    }

    #[test]
    fn todos_become_fnscope_tasks() {
        let tasks = todos_to_tasks(&[
            json!({ "content": "Create schemas", "status": "completed", "priority": "high" }),
            json!({ "content": "Write code", "status": "in_progress", "priority": "high" }),
        ]);
        assert_eq!(tasks.len(), 2);
        assert_eq!(tasks[0].id, "todo-1");
        assert_eq!(tasks[0].status, "completed");
        assert_eq!(tasks[1].status, "in_progress");
    }

    #[test]
    fn translator_emits_step_thought_tool_and_reply_once() {
        let (root, store) = temp_store("translator");
        let store = Arc::new(store);
        let session = store
            .get_or_create_assistant_session(&root.to_string_lossy())
            .expect("session");
        store
            .open_agent_scope("s1", &session.id, 1, None, "build", "Execution Scope")
            .expect("scope");
        let mut emitter = Emitter::new(Arc::clone(&store), session.id.clone(), "s1".to_owned());
        let mut state = TurnState::new(HashSet::new());
        let running = assistant_message(
            "msg_a",
            vec![
                json!({ "id": "p1", "type": "reasoning", "text": "", "time": { "start": 1000 } }),
                json!({
                    "id": "p2", "type": "tool", "tool": "fnscope_workspace_read_file",
                    "callID": "call_1",
                    "state": { "status": "running", "input": { "path": "src/main.ts" } }
                }),
            ],
        );
        state.observe_messages(&[running.clone()], &mut emitter);
        state.observe_messages(&[running], &mut emitter);
        let done = assistant_message(
            "msg_a",
            vec![
                json!({ "id": "p1", "type": "reasoning", "text": "Reading the file.", "time": { "start": 1000, "end": 1500 } }),
                json!({
                    "id": "p2", "type": "tool", "tool": "fnscope_workspace_read_file",
                    "callID": "call_1",
                    "state": {
                        "status": "completed", "input": { "path": "src/main.ts" },
                        "output": "export const x = 1;",
                        "time": { "start": 1000, "end": 1500 }
                    }
                }),
                json!({ "id": "p3", "type": "step-finish", "reason": "tool-calls" }),
            ],
        );
        state.observe_messages(&[done], &mut emitter);
        let final_message = assistant_message(
            "msg_b",
            vec![
                json!({ "id": "p4", "type": "reasoning", "text": "Done.", "time": { "start": 2000, "end": 2200 } }),
                json!({ "id": "p5", "type": "text", "text": "Final answer." }),
                json!({ "id": "p6", "type": "step-finish", "reason": "stop" }),
            ],
        );
        state.observe_messages(&[final_message], &mut emitter);
        let answer = state.finish(&mut emitter);
        assert_eq!(answer, "Final answer.");
        let events = store
            .list_agent_events(&session.id, "s1", 0)
            .expect("events")
            .into_iter()
            .map(|event| event.kind)
            .collect::<Vec<_>>();
        assert_eq!(
            events.iter().filter(|kind| **kind == "StepStarted").count(),
            2
        );
        assert_eq!(
            events
                .iter()
                .filter(|kind| **kind == "ThoughtCompleted")
                .count(),
            2
        );
        assert_eq!(
            events
                .iter()
                .filter(|kind| **kind == "ActionProposed")
                .count(),
            1
        );
        assert_eq!(
            events.iter().filter(|kind| **kind == "Observation").count(),
            1
        );
        assert_eq!(
            events.iter().filter(|kind| **kind == "FinalReply").count(),
            1
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn session_mapping_round_trips_and_is_overwritable() {
        let (root, store) = temp_store("mapping");
        let session = store
            .get_or_create_assistant_session(&root.to_string_lossy())
            .expect("session");
        assert_eq!(store.opencode_session_id(&session.id).expect("read"), None);
        store
            .set_opencode_session(&session.id, "ses_one", "/tmp/project")
            .expect("set");
        assert_eq!(
            store.opencode_session_id(&session.id).expect("read"),
            Some("ses_one".to_owned())
        );
        store
            .set_opencode_session(&session.id, "ses_two", "/tmp/project")
            .expect("replace");
        assert_eq!(
            store.opencode_session_id(&session.id).expect("read"),
            Some("ses_two".to_owned())
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn session_bindings_are_isolated_per_tool_mode_and_mcp_is_restored() {
        let (root, store) = temp_store("mode-sessions");
        let session = store
            .get_or_create_assistant_session(&root.to_string_lossy())
            .expect("session");
        let mcp = opencode_engine_id("mcp");
        let cli = opencode_engine_id("cli");
        assert_ne!(mcp, cli);
        store
            .set_engine_session(mcp, &session.id, "ses_mcp", "/tmp/project")
            .expect("mcp binding");
        store
            .set_engine_session(cli, &session.id, "ses_cli", "/tmp/project")
            .expect("cli binding");
        // Switching back to MCP finds its untouched binding, never the CLI one.
        assert_eq!(
            store.engine_session_id(mcp, &session.id).expect("read mcp"),
            Some("ses_mcp".to_owned())
        );
        assert_eq!(
            store.engine_session_id(cli, &session.id).expect("read cli"),
            Some("ses_cli".to_owned())
        );
        // The `both` engine has its own empty slot; no mode shares another's binding.
        assert_eq!(
            store
                .engine_session_id(opencode_engine_id("both"), &session.id)
                .expect("read both"),
            None
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn sidecar_cli_env_sets_scoping_vars_only_for_non_mcp_modes() {
        let store = Path::new("/tmp/fnscope.sqlite");
        let mcp = sidecar_cli_env(
            "mcp",
            "build",
            "full",
            "project-1",
            "http://127.0.0.1:1234",
            Some(store),
        );
        assert!(mcp.is_empty());

        for mode in ["cli", "both"] {
            let vars = sidecar_cli_env(
                mode,
                "plan",
                "limited",
                "project-1",
                "http://127.0.0.1:1234",
                Some(store),
            );
            let map: HashMap<&str, &str> = vars
                .iter()
                .map(|(key, value)| (*key, value.as_str()))
                .collect();
            assert_eq!(map.get("FNSCOPE_TOOL_MODE").copied(), Some(mode));
            assert_eq!(map.get("FNSCOPE_TURN_MODE").copied(), Some("plan"));
            assert_eq!(map.get("FNSCOPE_ACCESS").copied(), Some("limited"));
            assert_eq!(map.get("FNSCOPE_SCOPE").copied(), Some("project-1"));
            assert_eq!(
                map.get("FNSCOPE_SERVER_URL").copied(),
                Some("http://127.0.0.1:1234")
            );
            assert_eq!(map.get("FNSCOPE_DB").copied(), Some("/tmp/fnscope.sqlite"));
        }
        let without_store = sidecar_cli_env(
            "cli",
            "build",
            "full",
            "project-1",
            "http://127.0.0.1:1234",
            None,
        );
        assert!(!without_store.iter().any(|(key, _)| *key == "FNSCOPE_DB"));

        let existing = env::join_paths([Path::new("/usr/bin"), Path::new("/bin")])
            .expect("joined existing PATH");
        let joined = prepend_path(Some(existing.as_os_str()), Path::new("/opt/fnscope/bin"))
            .expect("joined PATH");
        let dirs: Vec<PathBuf> = env::split_paths(&joined).collect();
        assert_eq!(dirs.first(), Some(&PathBuf::from("/opt/fnscope/bin")));
        assert!(dirs.iter().any(|dir| dir == Path::new("/usr/bin")));
    }

    #[test]
    fn tool_mode_env_override_wins_over_saved_setting() {
        let manager = OpencodeManager {
            settings: OpencodeSettings {
                env_override: None,
                opencode_bin: PathBuf::from("opencode"),
                available: false,
                model: None,
                agent: "build".to_owned(),
                tool_mode: Some("cli".to_owned()),
            },
            preference: Mutex::new("auto".to_owned()),
            tool_mode: Mutex::new("mcp".to_owned()),
            sidecars: Mutex::new(HashMap::new()),
            active_traces: Mutex::new(HashMap::new()),
            installed_binary: Mutex::new(None),
            engine_dir: Mutex::new(None),
            provider_catalog: Mutex::new(None),
            cli_catalog: Mutex::new(None),
        };
        manager.apply_tool_mode("mcp");
        assert_eq!(manager.tool_mode(), "cli");
        assert_eq!(manager.tool_mode_env_override().as_deref(), Some("cli"));

        let saved = OpencodeManager {
            settings: OpencodeSettings {
                env_override: None,
                opencode_bin: PathBuf::from("opencode"),
                available: false,
                model: None,
                agent: "build".to_owned(),
                tool_mode: None,
            },
            preference: Mutex::new("auto".to_owned()),
            tool_mode: Mutex::new("mcp".to_owned()),
            sidecars: Mutex::new(HashMap::new()),
            active_traces: Mutex::new(HashMap::new()),
            installed_binary: Mutex::new(None),
            engine_dir: Mutex::new(None),
            provider_catalog: Mutex::new(None),
            cli_catalog: Mutex::new(None),
        };
        assert_eq!(saved.tool_mode(), "mcp");
        assert_eq!(saved.tool_mode_env_override(), None);
        saved.apply_tool_mode("both");
        assert_eq!(saved.tool_mode(), "both");
        saved.apply_tool_mode("not-a-mode");
        assert_eq!(saved.tool_mode(), "mcp");
    }

    #[test]
    fn model_env_override_reports_provider_and_model() {
        let manager = OpencodeManager {
            settings: OpencodeSettings {
                env_override: None,
                opencode_bin: PathBuf::from("opencode"),
                available: false,
                model: Some(("opencode".to_owned(), "hy4.1-flash".to_owned())),
                agent: "build".to_owned(),
                tool_mode: None,
            },
            preference: Mutex::new("auto".to_owned()),
            tool_mode: Mutex::new("mcp".to_owned()),
            sidecars: Mutex::new(HashMap::new()),
            active_traces: Mutex::new(HashMap::new()),
            installed_binary: Mutex::new(None),
            engine_dir: Mutex::new(None),
            provider_catalog: Mutex::new(None),
            cli_catalog: Mutex::new(None),
        };
        assert_eq!(
            manager.model_env_override().as_deref(),
            Some("opencode/hy4.1-flash")
        );
    }

    #[test]
    fn turn_env_snapshot_ignores_mcp_and_tracks_cli_policy() {
        let store = Path::new("/tmp/fnscope.sqlite");
        assert_eq!(turn_env("mcp", "plan", "limited", Some(store)), "");
        assert_eq!(turn_env("mcp", "build", "full", None), "");
        let cli_build = turn_env("cli", "build", "full", Some(store));
        let cli_plan = turn_env("cli", "plan", "full", Some(store));
        let cli_limited = turn_env("cli", "build", "limited", Some(store));
        assert_ne!(cli_build, cli_plan);
        assert_ne!(cli_build, cli_limited);
        assert_ne!(cli_build, turn_env("both", "build", "full", Some(store)));
        assert_eq!(cli_build, turn_env("cli", "build", "full", Some(store)));
    }

    #[test]
    fn provider_config_uses_fnscope_settings_and_env_key() {
        let provider = OpencodeProvider {
            base_url: "https://api.example/v1".to_owned(),
            model: "gpt-x".to_owned(),
            model_source: String::new(),
            api_key: Some("sk-secret".to_owned()),
        };
        let config =
            opencode_config_value("project-1", "http://127.0.0.1:1234", Some(&provider), "mcp");
        assert_eq!(
            config["provider"]["fnscope"]["options"]["baseURL"],
            "https://api.example/v1"
        );
        assert_eq!(
            config["provider"]["fnscope"]["options"]["apiKey"],
            "{env:FNSCOPE_OPENCODE_API_KEY}"
        );
        assert_eq!(
            config["provider"]["fnscope"]["models"]["gpt-x"]["name"],
            "gpt-x"
        );
        assert_eq!(config["model"], "fnscope/gpt-x");
        assert_eq!(config["permission"]["bash"], "deny");
        assert_eq!(config["permission"]["edit"], "ask");
        assert_eq!(config["permission"]["*"], "allow");
        assert_eq!(
            config["mcp"]["fnscope"]["url"],
            "http://127.0.0.1:1234/api/scopes/project-1/agent/mcp"
        );
        let serialized =
            opencode_config_json("project-1", "http://127.0.0.1:1234", Some(&provider), "mcp");
        assert!(!serialized.contains("sk-secret"));
        assert!(serialized.contains("{env:FNSCOPE_OPENCODE_API_KEY}"));

        let keyless = OpencodeProvider {
            base_url: "http://localhost:11434/v1".to_owned(),
            model: "local".to_owned(),
            model_source: String::new(),
            api_key: None,
        };
        let plain =
            opencode_config_value("project-1", "http://127.0.0.1:1234", Some(&keyless), "mcp");
        assert!(plain["provider"]["fnscope"]["options"]
            .get("apiKey")
            .is_none());
        let none = opencode_config_value("project-1", "http://127.0.0.1:1234", None, "mcp");
        assert!(none.get("provider").is_none());

        let native = OpencodeProvider {
            base_url: "https://api.example/v1".to_owned(),
            model: "opencode/deepseek-v4.1-flash-free".to_owned(),
            model_source: "opencode".to_owned(),
            api_key: Some("sk-secret".to_owned()),
        };
        assert_eq!(
            native.native_model(),
            Some(("opencode", "deepseek-v4.1-flash-free"))
        );
        let native_config =
            opencode_config_value("project-1", "http://127.0.0.1:1234", Some(&native), "mcp");
        assert!(native_config.get("provider").is_none());
        assert!(native_config.get("model").is_none());
        let body = sidecar_prompt_body(
            "hi",
            "build",
            "build",
            Some(("opencode", "deepseek-v4.1-flash-free")),
            Some("high"),
            "mcp",
        );
        assert_eq!(body["model"]["providerID"], "opencode");
        assert_eq!(body["model"]["modelID"], "deepseek-v4.1-flash-free");
        assert_eq!(body["variant"], "high");
    }

    #[test]
    fn cli_tool_mode_omits_the_mcp_server_and_isolates_sessions() {
        let mcp = opencode_config_value("project-1", "http://127.0.0.1:1234", None, "mcp");
        assert_eq!(
            mcp["mcp"]["fnscope"]["url"],
            "http://127.0.0.1:1234/api/scopes/project-1/agent/mcp"
        );
        assert_eq!(mcp["mcp"]["fnscope"]["enabled"], true);
        let both = opencode_config_value("project-1", "http://127.0.0.1:1234", None, "both");
        assert_eq!(both["mcp"]["fnscope"]["enabled"], true);
        assert_eq!(both["permission"]["bash"], "deny");
        let cli = opencode_config_value("project-1", "http://127.0.0.1:1234", None, "cli");
        assert!(cli.get("mcp").is_none());
        assert_eq!(cli["permission"]["bash"], "ask");
        assert_eq!(opencode_engine_id("mcp"), "opencode");
        assert_eq!(opencode_engine_id("cli"), "opencode-cli");
        assert_eq!(opencode_engine_id("both"), "opencode-both");
    }

    #[test]
    fn code_tool_mode_keeps_the_fnscope_mcp_url() {
        let code = opencode_config_value("project-1", "http://127.0.0.1:1234", None, "code");
        assert_eq!(
            code["mcp"]["fnscope"]["url"],
            "http://127.0.0.1:1234/api/scopes/project-1/agent/mcp"
        );
        assert_eq!(code["mcp"]["fnscope"]["enabled"], true);
        assert_eq!(code["permission"]["bash"], "deny");
        // Code Mode is MCP-shaped for process scoping: no CLI env or policy snapshot.
        assert_eq!(
            turn_env(
                "code",
                "plan",
                "limited",
                Some(Path::new("/tmp/fnscope.sqlite"))
            ),
            ""
        );
        assert!(sidecar_cli_env(
            "code",
            "build",
            "full",
            "project-1",
            "http://127.0.0.1:1234",
            None
        )
        .is_empty());
        // A distinct engine key keeps Code Mode history from overwriting MCP's.
        assert_eq!(opencode_engine_id("code"), "opencode-code");
        assert_eq!(opencode_engine_id("mcp"), "opencode");
    }

    #[test]
    fn watcher_opencode_config_is_deny_by_default_and_main_still_asks() {
        let allowed = vec![
            "workspace.read_file".to_owned(),
            "workspace.list_dir".to_owned(),
            // Even if a mutating tool slips into the saved allowlist, the
            // deny-by-default watcher config must not allow it.
            "workspace.write_file".to_owned(),
        ];
        let watcher = opencode_watcher_config_value(
            "project-1",
            "http://127.0.0.1:1234",
            None,
            "mcp",
            &allowed,
            "wat_1",
        );
        assert_eq!(watcher["permission"]["*"], "deny");
        assert_eq!(watcher["permission"]["bash"], "deny");
        assert_eq!(watcher["permission"]["edit"], "deny");
        assert_eq!(watcher["permission"]["write"], "deny");
        assert_eq!(watcher["permission"]["patch"], "deny");
        assert_eq!(watcher["permission"]["task"], "deny");
        assert_eq!(watcher["permission"]["read"], "allow");
        assert_eq!(
            watcher["permission"]["fnscope_workspace_read_file"],
            "allow"
        );
        assert_eq!(watcher["permission"]["fnscope_workspace_list_dir"], "allow");
        assert!(
            watcher["permission"]
                .get("fnscope_workspace_write_file")
                .is_none(),
            "mutating tools must not be allowed: {watcher}"
        );
        assert_eq!(
            watcher["mcp"]["fnscope"]["url"],
            "http://127.0.0.1:1234/api/scopes/project-1/agent/mcp?watcher=wat_1"
        );

        // Main session keeps its ask-per-mutation policy and URL; native bash is denied in MCP modes.
        let main = opencode_config_value("project-1", "http://127.0.0.1:1234", None, "mcp");
        assert_eq!(main["permission"]["*"], "allow");
        assert_eq!(main["permission"]["bash"], "deny");
        assert_eq!(
            main["mcp"]["fnscope"]["url"],
            "http://127.0.0.1:1234/api/scopes/project-1/agent/mcp"
        );

        let code = opencode_watcher_config_value(
            "project-1",
            "http://127.0.0.1:1234",
            None,
            "code",
            &allowed,
            "wat_1",
        );
        assert_eq!(code["permission"]["*"], "deny");
        assert_eq!(code["permission"]["fnscope_code_run"], "allow");
        assert!(code["permission"]
            .get("fnscope_workspace_write_file")
            .is_none());
        assert_eq!(
            code["mcp"]["fnscope"]["url"],
            "http://127.0.0.1:1234/api/scopes/project-1/agent/mcp?watcher=wat_1"
        );

        // The no-tools sentinel admits nothing beyond native reads.
        let none = opencode_watcher_permission_config("mcp", &["__watcher_no_tools__".to_owned()]);
        assert_eq!(none["*"], "deny");
        assert!(none.get("fnscope___watcher_no_tools__").is_none());
    }

    #[test]
    fn limited_opencode_ask_fails_closed_without_a_live_ui() {
        let _lock = stream::test_sse_lock();
        let (root, store) = temp_store("permission-unavailable");
        let store = Arc::new(store);
        let session = store
            .get_or_create_assistant_session(&root.to_string_lossy())
            .expect("session");
        // A stream attached for another session must not make this session's
        // prompt answerable (regression for the old process-global counter).
        let foreign_session = format!("as_opencode_foreign_{}", std::process::id());
        let _foreign_ui = stream::attach_sse_client(&foreign_session);
        assert!(stream::has_live_sse_client(&foreign_session));
        assert!(!stream::has_live_sse_client(&session.id));
        let config = crate::workspace::WorkspaceConfig {
            scopes: vec![crate::workspace::ScopeConfig {
                id: "s1".to_owned(),
                label: "OpenCode test".to_owned(),
                note: String::new(),
                scan_root: root.clone(),
                display_root: ".".to_owned(),
                manifest_path: root.join("fnscope.json"),
                project_root: None,
                default_function_id: None,
                invoke_mode: None,
            }],
            default_scope: "s1".to_owned(),
            bind: "127.0.0.1:0".parse().expect("addr"),
            invoke_mode: crate::InvokeMode::Simulate,
            watch: false,
            db_path: None,
        };
        let registry = Arc::new(crate::workspace::ScopeRegistry::new(config));
        let rescan = crate::rescan::RescanCoordinator::new(Some(Arc::clone(&store)), registry);
        // One-shot mock OpenCode reply endpoint: captures the permission reply body.
        let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
        let port = listener.local_addr().expect("addr").port();
        let (sender, receiver) = mpsc::channel::<String>();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().expect("accept");
            let mut data = Vec::new();
            let mut buffer = [0u8; 1024];
            loop {
                let read = socket.read(&mut buffer).expect("read request");
                if read == 0 {
                    break;
                }
                data.extend_from_slice(&buffer[..read]);
                let text = String::from_utf8_lossy(&data);
                if let Some(head) = text.find("\r\n\r\n") {
                    let length = text[..head]
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().ok())
                                .flatten()
                        })
                        .unwrap_or(0);
                    if data.len() >= head + 4 + length {
                        let _ = sender.send(text[head + 4..head + 4 + length].to_owned());
                        let _ = socket.write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}",
                        );
                        break;
                    }
                }
            }
        });
        let client = OpenCodeClient::new(format!("http://127.0.0.1:{port}"));
        let input = OpencodeTurnInput {
            store: Arc::clone(&store),
            session_id: session.id.clone(),
            assistant_seq: 1,
            project_scope_id: "project-1".to_owned(),
            mcp_base_url: "http://127.0.0.1:1".to_owned(),
            root: root.clone(),
            mode: "build".to_owned(),
            access: "limited".to_owned(),
            question: String::new(),
            context: String::new(),
            provider: None,
            thinking: None,
            watcher_id: None,
            allowed_tools: Vec::new(),
            read_only: false,
            cancel: CancelToken::new(),
            rescan,
            retry_on_transport_failure: false,
        };
        let mut emitter = Emitter::new(Arc::clone(&store), session.id.clone(), "s1".to_owned());
        let mut handled = HashSet::new();
        let event = json!({
            "type": "permission.asked",
            "properties": { "id": "req1", "permission": "bash", "patterns": ["echo hi"] }
        });
        let started = Instant::now();
        handle_permission_event(
            &event,
            &client,
            &input,
            "s1",
            started + Duration::from_secs(600),
            &mut handled,
            &mut emitter,
            None,
        );
        let body = receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("permission reply");
        server.join().expect("mock server");
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "fail closed must not wait for the approval deadline"
        );
        let reply: Value = serde_json::from_str(&body).expect("reply json");
        assert_eq!(reply["reply"], "reject", "{body}");
        assert_eq!(reply["message"], "permission_unavailable", "{body}");
        let events = store
            .list_agent_events(&session.id, "s1", 0)
            .unwrap_or_default();
        assert!(
            events.iter().all(|event| event.kind != "PermissionAsked"),
            "no unanswerable prompt is recorded"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn watcher_opencode_permission_bridge_denies_bash_even_in_build_mode() {
        let _lock = stream::test_sse_lock();
        let (root, store) = temp_store("watcher-permission");
        let store = Arc::new(store);
        let session = store
            .get_or_create_assistant_session(&root.to_string_lossy())
            .expect("session");
        let config = crate::workspace::WorkspaceConfig {
            scopes: vec![crate::workspace::ScopeConfig {
                id: "s1".to_owned(),
                label: "OpenCode watcher test".to_owned(),
                note: String::new(),
                scan_root: root.clone(),
                display_root: ".".to_owned(),
                manifest_path: root.join("fnscope.json"),
                project_root: None,
                default_function_id: None,
                invoke_mode: None,
            }],
            default_scope: "s1".to_owned(),
            bind: "127.0.0.1:0".parse().expect("addr"),
            invoke_mode: crate::InvokeMode::Simulate,
            watch: false,
            db_path: None,
        };
        let registry = Arc::new(crate::workspace::ScopeRegistry::new(config));
        let rescan = crate::rescan::RescanCoordinator::new(Some(Arc::clone(&store)), registry);
        let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
        let port = listener.local_addr().expect("addr").port();
        let (sender, receiver) = mpsc::channel::<String>();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().expect("accept");
            let mut data = Vec::new();
            let mut buffer = [0u8; 1024];
            loop {
                let read = socket.read(&mut buffer).expect("read request");
                if read == 0 {
                    break;
                }
                data.extend_from_slice(&buffer[..read]);
                let text = String::from_utf8_lossy(&data);
                if let Some(head) = text.find("\r\n\r\n") {
                    let length = text[..head]
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().ok())
                                .flatten()
                        })
                        .unwrap_or(0);
                    if data.len() >= head + 4 + length {
                        let _ = sender.send(text[head + 4..head + 4 + length].to_owned());
                        let _ = socket.write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}",
                        );
                        break;
                    }
                }
            }
        });
        let client = OpenCodeClient::new(format!("http://127.0.0.1:{port}"));
        let input = OpencodeTurnInput {
            store: Arc::clone(&store),
            session_id: session.id.clone(),
            assistant_seq: 1,
            project_scope_id: "project-1".to_owned(),
            mcp_base_url: "http://127.0.0.1:1".to_owned(),
            root: root.clone(),
            // Even in build/full the watcher policy stays read-only.
            mode: "build".to_owned(),
            access: "full".to_owned(),
            question: String::new(),
            context: String::new(),
            provider: None,
            thinking: None,
            watcher_id: Some("wat_isolated".to_owned()),
            allowed_tools: vec!["workspace.read_file".to_owned()],
            read_only: true,
            cancel: CancelToken::new(),
            rescan,
            retry_on_transport_failure: false,
        };
        let mut emitter = Emitter::new(Arc::clone(&store), session.id.clone(), "s1".to_owned());
        let mut handled = HashSet::new();
        let event = json!({
            "type": "permission.asked",
            "properties": { "id": "req_wat", "permission": "bash", "patterns": ["rm -rf project"] }
        });
        let started = Instant::now();
        handle_permission_event(
            &event,
            &client,
            &input,
            "s1",
            started + Duration::from_secs(600),
            &mut handled,
            &mut emitter,
            None,
        );
        let body = receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("permission reply");
        server.join().expect("mock server");
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "watcher denial must not wait for the approval deadline"
        );
        let reply: Value = serde_json::from_str(&body).expect("reply json");
        assert_eq!(reply["reply"], "reject", "{body}");
        assert_eq!(
            reply["message"], "fnscope policy denies this action",
            "{body}"
        );

        // Unknown non-mutation asks fail closed immediately (no UI can answer).
        let (sender2, receiver2) = mpsc::channel::<String>();
        let listener2 = TcpListener::bind("127.0.0.1:0").expect("listener2");
        let port2 = listener2.local_addr().expect("addr2").port();
        let server2 = std::thread::spawn(move || {
            let (mut socket, _) = listener2.accept().expect("accept2");
            let mut data = Vec::new();
            let mut buffer = [0u8; 1024];
            loop {
                let read = socket.read(&mut buffer).expect("read2");
                if read == 0 {
                    break;
                }
                data.extend_from_slice(&buffer[..read]);
                let text = String::from_utf8_lossy(&data);
                if let Some(head) = text.find("\r\n\r\n") {
                    let length = text[..head]
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().ok())
                                .flatten()
                        })
                        .unwrap_or(0);
                    if data.len() >= head + 4 + length {
                        let _ = sender2.send(text[head + 4..head + 4 + length].to_owned());
                        let _ = socket.write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}",
                        );
                        break;
                    }
                }
            }
        });
        let client2 = OpenCodeClient::new(format!("http://127.0.0.1:{port2}"));
        let mut handled2 = HashSet::new();
        let ask = json!({
            "type": "permission.asked",
            "properties": { "id": "req_wat_ask", "permission": "webfetch", "patterns": ["https://example.com"] }
        });
        let started2 = Instant::now();
        handle_permission_event(
            &ask,
            &client2,
            &input,
            "s1",
            started2 + Duration::from_secs(600),
            &mut handled2,
            &mut emitter,
            None,
        );
        let body2 = receiver2
            .recv_timeout(Duration::from_secs(5))
            .expect("permission reply 2");
        server2.join().expect("mock server 2");
        assert!(
            started2.elapsed() < Duration::from_secs(2),
            "watcher ask must fail closed instead of hanging"
        );
        let reply2: Value = serde_json::from_str(&body2).expect("reply2 json");
        assert_eq!(reply2["reply"], "reject", "{body2}");
        assert_eq!(
            reply2["message"], "fnscope policy denies this action",
            "{body2}"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn permission_policy_call_maps_opencode_names_to_canonical_tools() {
        let (name, args) = permission_policy_call("bash", &["rm -rf build".to_owned()]);
        assert_eq!(name, "terminal.run");
        assert_eq!(args["command"], "rm -rf build");
        let (name, args) =
            permission_policy_call("fnscope_workspace_write_file", &["src/app.ts".to_owned()]);
        assert_eq!(name, "workspace.write_file");
        assert_eq!(args["path"], "src/app.ts");
        let (name, _) =
            permission_policy_call("fnscope_blueprint_upsertSchema", &["Room".to_owned()]);
        assert_eq!(name, "blueprint.upsertSchema");
        let (name, args) = permission_policy_call("fnscope_workspace_generateCode", &[]);
        assert_eq!(name, "workspace.generateCode");
        assert_eq!(args["dryRun"], false);
    }

    #[test]
    fn sse_events_stream_thoughts_and_tools_once() {
        let (root, store) = temp_store("sse-stream");
        let store = Arc::new(store);
        let session = store
            .get_or_create_assistant_session(&root.to_string_lossy())
            .expect("session");
        store
            .open_agent_scope("s1", &session.id, 1, None, "build", "Execution Scope")
            .expect("scope");
        let mut emitter = Emitter::new(Arc::clone(&store), session.id.clone(), "s1".to_owned());
        let mut state = TurnState::new(HashSet::new());
        let event = |kind: &str, properties: Value| json!({ "id": "evt_test", "type": kind, "properties": properties });

        state.observe_event(
            "ses_test",
            &event(
                "message.updated",
                json!({ "sessionID": "ses_test", "info": { "id": "msg_a", "role": "assistant", "sessionID": "ses_test" } }),
            ),
            &mut emitter,
        );
        state.observe_event(
            "ses_test",
            &event(
                "message.part.updated",
                json!({
                    "sessionID": "ses_test",
                    "part": { "id": "prt_r", "messageID": "msg_a", "type": "reasoning", "text": "", "time": { "start": 1000 } }
                }),
            ),
            &mut emitter,
        );
        for delta in ["Think", "ing"] {
            state.observe_event(
                "ses_test",
                &event(
                    "message.part.delta",
                    json!({ "sessionID": "ses_test", "messageID": "msg_a", "partID": "prt_r", "field": "text", "delta": delta }),
                ),
                &mut emitter,
            );
        }
        let kinds = |store: &Store| -> Vec<String> {
            store
                .list_agent_events(&session.id, "s1", 0)
                .expect("events")
                .into_iter()
                .map(|event| event.kind)
                .collect()
        };
        let after_deltas = kinds(&store);
        assert_eq!(
            after_deltas
                .iter()
                .filter(|kind| *kind == "StepStarted")
                .count(),
            1
        );
        assert_eq!(
            after_deltas
                .iter()
                .filter(|kind| *kind == "ThoughtStarted")
                .count(),
            1
        );
        let delta_texts: Vec<String> = store
            .list_agent_events(&session.id, "s1", 0)
            .expect("events")
            .into_iter()
            .filter(|event| event.kind == "ThoughtDelta")
            .map(|event| {
                serde_json::from_str::<Value>(&event.payload_json).expect("payload")["text"]
                    .as_str()
                    .unwrap_or("")
                    .to_owned()
            })
            .collect();
        assert_eq!(delta_texts, vec!["Think".to_owned(), "ing".to_owned()]);

        state.observe_event(
            "ses_test",
            &event(
                "message.part.updated",
                json!({
                    "sessionID": "ses_test",
                    "part": { "id": "prt_r", "messageID": "msg_a", "type": "reasoning", "text": "Thinking", "time": { "start": 1000, "end": 1500 } }
                }),
            ),
            &mut emitter,
        );
        state.observe_event(
            "ses_test",
            &event(
                "message.part.updated",
                json!({
                    "sessionID": "ses_test",
                    "part": {
                        "id": "prt_t", "messageID": "msg_a", "type": "tool", "tool": "fnscope_workspace_read_file", "callID": "call-1",
                        "state": { "status": "running", "input": { "path": "src/app.ts" } }
                    }
                }),
            ),
            &mut emitter,
        );
        state.observe_event(
            "ses_test",
            &event(
                "message.part.updated",
                json!({
                    "sessionID": "ses_test",
                    "part": {
                        "id": "prt_t", "messageID": "msg_a", "type": "tool", "tool": "fnscope_workspace_read_file", "callID": "call-1",
                        "state": {
                            "status": "completed", "input": { "path": "src/app.ts" },
                            "output": "{\"summary\":\"Read src/app.ts\",\"data\":{\"path\":\"src/app.ts\"}}",
                            "time": { "start": 1000, "end": 1040 }
                        }
                    }
                }),
            ),
            &mut emitter,
        );
        // A polling snapshot of the same message must not duplicate any row.
        state.observe_messages(
            &[assistant_message(
                "msg_a",
                vec![
                    json!({ "id": "prt_r", "type": "reasoning", "text": "Thinking", "time": { "start": 1000, "end": 1500 } }),
                    json!({
                        "id": "prt_t", "type": "tool", "tool": "fnscope_workspace_read_file", "callID": "call-1",
                        "state": {
                            "status": "completed", "input": { "path": "src/app.ts" },
                            "output": "{\"summary\":\"Read src/app.ts\",\"data\":{\"path\":\"src/app.ts\"}}",
                            "time": { "start": 1000, "end": 1040 }
                        }
                    }),
                ],
            )],
            &mut emitter,
        );
        let events = kinds(&store);
        assert_eq!(
            events
                .iter()
                .filter(|kind| *kind == "ThoughtCompleted")
                .count(),
            1
        );
        assert_eq!(
            events
                .iter()
                .filter(|kind| *kind == "ActionProposed")
                .count(),
            1
        );
        assert_eq!(
            events
                .iter()
                .filter(|kind| *kind == "ActionStarted")
                .count(),
            1
        );
        assert_eq!(
            events.iter().filter(|kind| *kind == "Observation").count(),
            1
        );
        assert_eq!(
            events.iter().filter(|kind| *kind == "StepStarted").count(),
            1
        );
        let _ = fs::remove_dir_all(root);
    }

    fn tar_header(name: &str, size: usize, typeflag: u8) -> [u8; 512] {
        let mut header = [0u8; 512];
        let name_bytes = name.as_bytes();
        header[..name_bytes.len().min(100)]
            .copy_from_slice(&name_bytes[..name_bytes.len().min(100)]);
        let size_text = format!("{size:011o}\0");
        header[124..136].copy_from_slice(size_text.as_bytes());
        header[156] = typeflag;
        header
    }

    #[test]
    fn install_extracts_binary_from_npm_tar_gz() {
        use flate2::write::GzEncoder;
        use flate2::Compression;
        let mut tar = Vec::new();
        for (name, data) in [
            (
                "package/package.json",
                br#"{"name":"opencode-linux-x64"}"#.as_slice(),
            ),
            ("package/bin/opencode", b"FAKE-OPENCODE-BINARY".as_slice()),
        ] {
            tar.extend_from_slice(&tar_header(name, data.len(), b'0'));
            tar.extend_from_slice(data);
            let padding = (512 - (data.len() % 512)) % 512;
            tar.extend(std::iter::repeat_n(0u8, padding));
        }
        tar.extend_from_slice(&[0u8; 1024]);
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&tar).expect("write tar");
        let archive = encoder.finish().expect("gzip");
        let extracted = extract_opencode_from_tar_gz(&archive).expect("extract");
        assert_eq!(extracted, b"FAKE-OPENCODE-BINARY");
        assert!(extract_opencode_from_tar_gz(b"not a tarball").is_err());
    }

    #[test]
    fn prune_stale_removes_old_engine_temp_dirs_and_keeps_fresh() {
        let root = env::temp_dir().join(format!(
            "fnscope-opencode-prune-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let stale = root.join("old-scope");
        let fresh = root.join("new-scope");
        fs::create_dir_all(&stale).expect("stale dir");
        fs::create_dir_all(&fresh).expect("fresh dir");
        fs::write(stale.join("opencode.log"), "old").expect("file");
        assert_eq!(prune_stale_in(&root, Duration::from_secs(3600)), 0);
        assert!(stale.exists() && fresh.exists());
        assert_eq!(prune_stale_in(&root, Duration::ZERO), 2);
        assert!(!stale.exists() && !fresh.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn tokens_usage_maps_cache_reads_and_provider_total() {
        let tokens = json!({
            "total": 24923,
            "input": 469,
            "output": 150,
            "reasoning": 496,
            "cache": { "write": 0, "read": 23808 }
        });
        let usage = tokens_usage(Some(&tokens)).expect("usage");
        assert_eq!(usage.input_tokens, 469);
        assert_eq!(usage.output_tokens, 150);
        assert_eq!(usage.reasoning_tokens, 496);
        assert_eq!(usage.cached_tokens, 23808);
        assert_eq!(usage.total_tokens, 24923);

        // Older snapshots may omit `total`; the components still add up.
        let fallback = tokens_usage(Some(&json!({ "input": 10, "output": 5 }))).expect("fallback");
        assert_eq!(fallback.total_tokens, 15);
        assert!(tokens_usage(None).is_none());
    }

    #[test]
    fn cleanup_project_removes_scope_temp_dir_and_registered_binary_is_used() {
        let (root, store) = temp_store("cleanup");
        store
            .get_or_create_assistant_session(&root.to_string_lossy())
            .expect("session");
        let manager = OpencodeManager::from_env();
        let project_scope = format!("cleanup-{}-{}", std::process::id(), 7);
        let dir = env::temp_dir()
            .join(SIDECAR_TEMP_DIR)
            .join(sanitize_component(&project_scope));
        fs::create_dir_all(&dir).expect("temp dir");
        fs::write(dir.join("opencode.log"), "log").expect("log");
        manager.cleanup_project(&project_scope);
        assert!(!dir.exists());

        let installed = installed_opencode_path(&root.join("engines"));
        manager.register_binary(installed.clone());
        assert!(manager.binary_available());
        assert_eq!(
            manager.status().binary,
            installed.to_string_lossy().into_owned()
        );
        let _ = fs::remove_dir_all(&root);
    }
}
