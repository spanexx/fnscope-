//! OpenCode sidecar runtime: one OpenCode server per project scope, one session
//! per fnscope conversation, and our native MCP tool catalog as its tool surface.
//!
//! This module owns process lifecycle, session mapping and OpenCode message polling.
//! It reuses the existing `AgentEvent` store/broadcast stream so the browser drawer
//! and exports keep working unchanged.

use crate::agent::run::AgentTurnResult;
use crate::agent::stream;
use crate::agent::trace::Tracer;
use fnscope_agent::events::args_preview;
use fnscope_agent::{AgentEvent, CancelToken, TaskItem};
use fnscope_store::Store;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs::{self, File};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Environment switch that selects the OpenCode runtime instead of the Rust loop.
pub const RUNTIME_ENV: &str = "FNSCOPE_AGENT_RUNTIME";
/// Optional explicit OpenCode binary path.
pub const OPENCODE_BIN_ENV: &str = "FNSCOPE_OPENCODE_BIN";
/// Optional `provider/model` override passed to OpenCode prompts.
pub const OPENCODE_MODEL_ENV: &str = "FNSCOPE_OPENCODE_MODEL";
/// Optional agent name (`build`, `plan`, ...) passed to OpenCode prompts.
pub const OPENCODE_AGENT_ENV: &str = "FNSCOPE_OPENCODE_AGENT";
/// Upper bound for one OpenCode turn.
const TURN_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// Poll interval while watching one OpenCode session.
const POLL_INTERVAL: Duration = Duration::from_millis(300);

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
        Self {
            env_override,
            opencode_bin,
            available,
            model,
            agent,
        }
    }
}

/// Finds an OpenCode binary suitable for the current host.
///
/// On WSL/Linux the Windows npm shim is intentionally skipped: it binds a Windows
/// loopback listener that a Linux server cannot reach. The native `~/.opencode/bin`
/// install is preferred, then PATH.
fn resolve_opencode_binary() -> Option<PathBuf> {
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

/// One running OpenCode headless server bound to a project scope.
struct Sidecar {
    base_url: String,
    child: Mutex<Child>,
    log_path: PathBuf,
    config_path: PathBuf,
}

impl Sidecar {
    /// True while the sidecar process has not exited.
    fn is_alive(&self) -> bool {
        self.child
            .lock()
            .map(|mut child| matches!(child.try_wait(), Ok(None)))
            .unwrap_or(false)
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
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = fs::remove_file(&self.config_path);
    }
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
    sidecars: Mutex<HashMap<String, Arc<Sidecar>>>,
    active_traces: Mutex<HashMap<String, Arc<Tracer>>>,
}

impl OpencodeManager {
    /// Builds a manager from the current process environment.
    pub fn from_env() -> Self {
        Self {
            settings: OpencodeSettings::from_env(),
            preference: Mutex::new("auto".to_owned()),
            sidecars: Mutex::new(HashMap::new()),
            active_traces: Mutex::new(HashMap::new()),
        }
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
                } else if self.settings.available {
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
        let reason = if !self.settings.available {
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
            available: self.settings.available,
            env_forced: self.settings.env_override.is_some(),
            binary: self.settings.opencode_bin.to_string_lossy().into_owned(),
            reason,
        }
    }

    /// Returns the live sidecar for a project scope, spawning it on first use.
    fn ensure_sidecar(
        &self,
        project_scope_id: &str,
        root: &Path,
        mcp_base_url: &str,
    ) -> anyhow::Result<Arc<Sidecar>> {
        if !self.settings.available {
            anyhow::bail!(
                "OpenCode binary was not found; install OpenCode or set {OPENCODE_BIN_ENV}"
            );
        }
        let mut sidecars = self
            .sidecars
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let tracer = self.active_tracer(project_scope_id);
        if let Some(sidecar) = sidecars.get(project_scope_id) {
            if sidecar.is_alive() {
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
                tracer.record(
                    "sidecar.dead",
                    "tracked sidecar exited; respawning",
                    Some(json!({
                        "baseUrl": sidecar.base_url,
                        "logTail": clip_text(&sidecar.log_tail(), 1200),
                    })),
                );
            }
            sidecars.remove(project_scope_id);
        }
        let sidecar = Arc::new(spawn_sidecar(
            &self.settings,
            project_scope_id,
            root,
            mcp_base_url,
            tracer.as_deref(),
        )?);
        sidecars.insert(project_scope_id.to_owned(), Arc::clone(&sidecar));
        Ok(sidecar)
    }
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
    /// User question, stored separately from hidden context.
    pub question: String,
    /// Rendered project context plus hidden focus/reply tail.
    pub context: String,
    /// Cooperative stop flag shared with the server run registry.
    pub cancel: CancelToken,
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

/// Clips one text value to a character budget for trace/log detail fields.
fn clip_text(text: &str, limit: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= limit {
        trimmed.to_owned()
    } else {
        format!(
            "{}…",
            trimmed
                .chars()
                .take(limit.saturating_sub(1))
                .collect::<String>()
        )
    }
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

/// Writes the per-scope OpenCode config with the fnscope remote MCP endpoint attached.
fn write_opencode_config(
    config_path: &Path,
    project_scope_id: &str,
    mcp_base_url: &str,
) -> anyhow::Result<()> {
    let mcp_url = format!(
        "{}/api/scopes/{}/agent/mcp",
        mcp_base_url.trim_end_matches('/'),
        project_scope_id
    );
    let config = json!({
        "$schema": "https://opencode.ai/config.json",
        "permission": "allow",
        "mcp": {
            "fnscope": {
                "type": "remote",
                "url": mcp_url,
                "enabled": true
            }
        }
    });
    fs::write(config_path, serde_json::to_vec_pretty(&config)?)?;
    Ok(())
}

/// Builds the command line for one sidecar process, handling `.cmd` shims on Windows.
fn sidecar_command(settings: &OpencodeSettings, port: u16) -> Command {
    let bin = &settings.opencode_bin;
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
    command
}

/// Spawns one OpenCode server and waits until its health endpoint answers.
fn spawn_sidecar(
    settings: &OpencodeSettings,
    project_scope_id: &str,
    root: &Path,
    mcp_base_url: &str,
    tracer: Option<&Tracer>,
) -> anyhow::Result<Sidecar> {
    let port = free_port()?;
    let directory = env::temp_dir()
        .join("fnscope-opencode")
        .join(sanitize_component(project_scope_id));
    fs::create_dir_all(&directory)?;
    let config_path = directory.join("opencode.json");
    let log_path = directory.join("opencode.log");
    write_opencode_config(&config_path, project_scope_id, mcp_base_url)?;
    let base_url = format!("http://127.0.0.1:{port}");
    let log = File::create(&log_path)?;
    let spawn_started = Instant::now();
    let child = sidecar_command(settings, port)
        .current_dir(root)
        .env("OPENCODE_CONFIG", &config_path)
        .env("OPENCODE_DISABLE_AUTOUPDATE", "1")
        .env_remove("OPENCODE_CONFIG_CONTENT")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(log))
        .spawn()
        .map_err(|error| {
            if let Some(tracer) = tracer {
                tracer.record(
                    "sidecar.spawn_failed",
                    format!(
                        "could not start `{}`: {error}",
                        settings.opencode_bin.display()
                    ),
                    Some(json!({ "bin": settings.opencode_bin.display().to_string() })),
                );
            }
            anyhow::anyhow!(
                "could not start OpenCode sidecar `{}`: {error}",
                settings.opencode_bin.display()
            )
        })?;
    let mut child = child;
    if let Some(tracer) = tracer {
        tracer.record(
            "sidecar.spawn",
            format!("spawned pid {} on {base_url}", child.id()),
            Some(json!({
                "bin": settings.opencode_bin.display().to_string(),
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
        config_path,
    })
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
            .map_err(|error| anyhow::anyhow!("GET {url} failed: {error}"))?;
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
            .map_err(|error| anyhow::anyhow!("POST {url} failed: {error}"))?;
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
            .map_err(|error| anyhow::anyhow!("POST {url} failed: {error}"))?;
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

/// Loads the durable OpenCode session for this conversation or creates one.
fn ensure_session(
    client: &OpenCodeClient,
    store: &Store,
    assistant_session_id: &str,
    title: &str,
    directory: &Path,
    tracer: Option<&Tracer>,
) -> anyhow::Result<String> {
    if let Some(existing) = store.opencode_session_id(assistant_session_id)? {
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
    store.set_opencode_session(assistant_session_id, &id, &directory.to_string_lossy())?;
    if let Some(tracer) = tracer {
        tracer.record(
            "session.create",
            format!("created OpenCode session {id}"),
            Some(json!({
                "opencodeSessionId": id,
                "assistantSessionId": assistant_session_id,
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
    scope_id: String,
    tracer: Option<Arc<Tracer>>,
    error: Option<String>,
    wrote: bool,
}

impl Emitter {
    fn new(store: Arc<Store>, scope_id: String) -> Self {
        Self::with_tracer(store, scope_id, None)
    }

    fn with_tracer(store: Arc<Store>, scope_id: String, tracer: Option<Arc<Tracer>>) -> Self {
        Self {
            store,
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
        match self
            .store
            .append_agent_event(&self.scope_id, kind, call_id.as_deref(), &payload)
        {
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
                stream::publish(&stored)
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

/// Builds a short one-line thought summary from raw reasoning markdown.
fn summarize_thought(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .map(|line| {
            line.trim_matches(|character: char| {
                character.is_whitespace() || matches!(character, '#' | '*' | '-' | '>' | '`')
            })
        })
        .find(|line| !line.is_empty())
        .unwrap_or("Thinking");
    let collapsed = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= 160 {
        collapsed
    } else {
        let mut out: String = collapsed.chars().take(159).collect();
        out.push('…');
        out
    }
}

/// Tool name without OpenCode's MCP server prefix (`fnscope_`).
fn tool_suffix(tool: &str) -> &str {
    tool.strip_prefix("fnscope_").unwrap_or(tool)
}

/// Maps a prefixed MCP tool back to the canonical fnscope catalog name for labels.
fn canonical_tool_name(tool: &str) -> String {
    let Some(rest) = tool.strip_prefix("fnscope_") else {
        return tool.to_owned();
    };
    for (prefix, namespace) in [
        ("workspace_", "workspace"),
        ("blueprint_", "blueprint"),
        ("terminal_", "terminal"),
        ("tools_", "tools"),
    ] {
        if let Some(tail) = rest.strip_prefix(prefix) {
            return format!("{namespace}.{tail}");
        }
    }
    rest.to_owned()
}

/// True when a tool mutates workspace files or blueprint state.
fn tool_is_mutating(tool: &str, input: &Value) -> bool {
    match tool_suffix(tool) {
        "workspace_write_file"
        | "workspace_patch_file"
        | "workspace_scanProject"
        | "terminal_run"
        | "blueprint_upsertSchema"
        | "blueprint_upsertDraft"
        | "blueprint_upsertEdge"
        | "blueprint_wireEdge"
        | "blueprint_deleteSchema"
        | "blueprint_deleteDraft"
        | "bash"
        | "write"
        | "edit"
        | "patch" => true,
        "workspace_generateCode" => input.get("dryRun").and_then(Value::as_bool) != Some(true),
        _ => false,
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
fn tool_action_label(tool: &str, input: &Value) -> String {
    if matches!(tool, "bash" | "shell") {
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

/// Converts OpenCode todo items to fnscope task rows.
fn todos_to_tasks(todos: &[Value]) -> Vec<TaskItem> {
    todos
        .iter()
        .enumerate()
        .filter_map(|(index, todo)| {
            let title = todo
                .get("content")
                .or_else(|| todo.get("title"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|title| !title.is_empty())?
                .to_owned();
            let status = match todo.get("status").and_then(Value::as_str) {
                Some("completed") => "completed",
                Some("in_progress") => "in_progress",
                _ => "pending",
            }
            .to_owned();
            Some(TaskItem {
                id: format!("todo-{}", index + 1),
                title,
                status,
            })
        })
        .collect()
}

/// Reads the fnscope task list returned by a `todo_write` observation.
fn tasks_from_tool_output(parsed: Option<&Value>) -> Option<Vec<TaskItem>> {
    let tasks = parsed?.get("data")?.get("tasks")?.as_array()?;
    let mapped: Vec<TaskItem> = tasks
        .iter()
        .filter_map(|task| {
            let id = task.get("id")?.as_str()?.trim().to_owned();
            let title = task.get("title")?.as_str()?.trim().to_owned();
            if id.is_empty() || title.is_empty() {
                return None;
            }
            let status = match task.get("status").and_then(Value::as_str) {
                Some("completed") => "completed",
                Some("in_progress") => "in_progress",
                _ => "pending",
            }
            .to_owned();
            Some(TaskItem { id, title, status })
        })
        .collect();
    Some(mapped)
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

/// Structured output the UI can render: the tool's data payload, else its text.
fn observation_output(parsed: Option<&Value>, state: &Value) -> Option<String> {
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
    state
        .get("output")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .filter(|output| !output.trim().is_empty())
}

/// Extracts a readable failure message from an OpenCode tool error payload.
fn tool_error_text(tool: &str, state: &Value) -> String {
    let raw = match state.get("error") {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    };
    if let Ok(parsed) = serde_json::from_str::<Value>(&raw) {
        if let Some(message) = parsed
            .pointer("/error/message")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|message| !message.is_empty())
        {
            return message.to_owned();
        }
        if let Some(summary) = parsed
            .get("summary")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|summary| !summary.is_empty())
        {
            return summary.to_owned();
        }
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        format!("{} failed", canonical_tool_name(tool))
    } else if trimmed.chars().count() <= 600 {
        trimmed.to_owned()
    } else {
        format!("{}…", trimmed.chars().take(599).collect::<String>())
    }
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
    finish_reason: Option<String>,
}

/// Pure-ish translator from OpenCode message snapshots to fnscope agent events.
struct TurnState {
    baseline: HashSet<String>,
    ordered_messages: Vec<String>,
    steps: HashMap<String, StepTrack>,
    next_step: usize,
    tools: HashMap<String, ToolTrack>,
    tasks: Vec<TaskItem>,
}

impl TurnState {
    fn new(baseline: HashSet<String>) -> Self {
        Self {
            baseline,
            ordered_messages: Vec::new(),
            steps: HashMap::new(),
            next_step: 1,
            tools: HashMap::new(),
            tasks: Vec::new(),
        }
    }

    fn has_new_assistant(&self) -> bool {
        !self.ordered_messages.is_empty()
    }

    /// True when the latest assistant message finished its final step.
    fn looks_complete(&self) -> bool {
        self.ordered_messages.iter().rev().any(|message_id| {
            self.steps
                .get(message_id)
                .and_then(|step| step.finish_reason.as_deref())
                == Some("stop")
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
            let is_new = !self.steps.contains_key(message_id);
            if is_new {
                let step_number = self.next_step;
                self.next_step += 1;
                self.ordered_messages.push(message_id.to_owned());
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
            }
            let parts = message
                .get("parts")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            for part in &parts {
                let part_type = part.get("type").and_then(Value::as_str).unwrap_or("");
                match part_type {
                    "reasoning" => {
                        let text = part.get("text").and_then(Value::as_str).unwrap_or("");
                        let end = part.pointer("/time/end").and_then(Value::as_u64);
                        let start = part.pointer("/time/start").and_then(Value::as_u64);
                        let mut start_thought = false;
                        if let Some(step) = self.steps.get_mut(message_id) {
                            if !text.trim().is_empty() {
                                step.reasoning_text = text.to_owned();
                                if !step.thought_started {
                                    step.thought_started = true;
                                    step.thought_started_at = Some(Instant::now());
                                    start_thought = true;
                                }
                            }
                        }
                        if start_thought {
                            let step_number = self
                                .steps
                                .get(message_id)
                                .map(|step| step.step)
                                .unwrap_or(1);
                            emitter.emit(AgentEvent::ThoughtStarted { step: step_number });
                        }
                        if end.is_some() {
                            let duration = match (start, end) {
                                (Some(start), Some(end)) => Some(end.saturating_sub(start)),
                                _ => None,
                            };
                            self.complete_thought(emitter, message_id, duration);
                        }
                    }
                    "text" => {
                        let part_id = part.get("id").and_then(Value::as_str).unwrap_or("");
                        let text = part.get("text").and_then(Value::as_str).unwrap_or("");
                        if let Some(step) = self.steps.get_mut(message_id) {
                            step.text_parts.insert(part_id.to_owned(), text.to_owned());
                        }
                    }
                    "tool" => {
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
                        let input_is_empty =
                            input.as_object().is_some_and(|object| object.is_empty());
                        let track = self.tools.entry(call_id.clone()).or_default();
                        track.last_status = Some(status.clone());
                        if !track.proposed && (status != "pending" || !input_is_empty) {
                            track.proposed = true;
                            track.started = true;
                            let preview = args_preview(&input, 600);
                            emitter.emit(AgentEvent::ActionProposed {
                                call_id: call_id.clone(),
                                tool: canonical_tool_name(&tool),
                                args_preview: preview,
                                args: Some(input.clone()),
                                risk: "unknown".to_owned(),
                                reason: None,
                            });
                            emitter.emit(AgentEvent::ActionStarted {
                                call_id: call_id.clone(),
                                label: tool_action_label(&tool, &input),
                            });
                        }
                        if !track.observed && status == "completed" {
                            track.observed = true;
                            let parsed = parsed_tool_output(&state);
                            let duration = match (
                                state.pointer("/time/start").and_then(Value::as_u64),
                                state.pointer("/time/end").and_then(Value::as_u64),
                            ) {
                                (Some(start), Some(end)) => Some(end.saturating_sub(start)),
                                _ => None,
                            };
                            let summary = tool_summary(&tool, &state, parsed.as_ref());
                            let output = observation_output(parsed.as_ref(), &state);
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
                                let paths = invalidated_paths(&input, data);
                                emitter.emit(AgentEvent::WorkspaceInvalidated { paths });
                            }
                        }
                        if !track.observed && status == "error" {
                            track.observed = true;
                            emitter.emit(AgentEvent::ActionFailed {
                                call_id: call_id.clone(),
                                error: tool_error_text(&tool, &state),
                                retryable: true,
                            });
                        }
                    }
                    "step-finish" => {
                        let reason = part
                            .get("reason")
                            .and_then(Value::as_str)
                            .unwrap_or("stop")
                            .to_owned();
                        self.complete_thought(emitter, message_id, None);
                        let step_number = self
                            .steps
                            .get(message_id)
                            .map(|step| step.step)
                            .unwrap_or(1);
                        let text = self
                            .steps
                            .get(message_id)
                            .map(|step| {
                                step.text_parts
                                    .values()
                                    .filter(|text| !text.trim().is_empty())
                                    .cloned()
                                    .collect::<Vec<_>>()
                                    .join("\n\n")
                            })
                            .unwrap_or_default();
                        let mut emit_interim = false;
                        if let Some(step) = self.steps.get_mut(message_id) {
                            if !step.finished {
                                step.finished = true;
                                step.finish_reason = Some(reason.clone());
                                if !text.trim().is_empty()
                                    && reason != "stop"
                                    && !step.interim_emitted
                                {
                                    step.interim_emitted = true;
                                    emit_interim = true;
                                }
                            }
                        }
                        if emit_interim {
                            emitter.emit(AgentEvent::InterimMessage {
                                step: step_number,
                                content: text.trim().to_owned(),
                            });
                        }
                    }
                    _ => {}
                }
            }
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
        if !answer.trim().is_empty() {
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
    let scope_id = format!("s{}", input.assistant_seq);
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
        scope_id.clone(),
        Some(trace_log_path(&input.project_scope_id)),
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
            "binary": manager.settings.opencode_bin.display().to_string(),
            "available": manager.settings.available,
            "model": manager.settings.model,
            "agent": manager.settings.agent,
            "assistantSessionId": input.session_id,
            "projectScopeId": input.project_scope_id,
            "assistantSeq": input.assistant_seq,
            "root": input.root.to_string_lossy(),
            "mcpBaseUrl": input.mcp_base_url,
            "questionChars": input.question.chars().count(),
            "contextChars": input.context.chars().count(),
        })),
    );
    manager.set_active_tracer(&input.project_scope_id, Arc::clone(&tracer));
    let mut emitter = Emitter::with_tracer(
        Arc::clone(&input.store),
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
    manager.clear_active_tracer(&input.project_scope_id);
    let (reason, answer) = match result {
        Ok((reason, answer)) => {
            tracer.record(
                "turn.finish",
                format!("reason={reason} answerChars={}", answer.chars().count()),
                None,
            );
            (reason, answer)
        }
        Err(error) => {
            tracer.record(
                "turn.error",
                clip_text(&error.to_string(), 600),
                Some(json!({ "error": error.to_string() })),
            );
            ("error", format!("OpenCode sidecar failed: {error}"))
        }
    };
    let status = if reason == "final" {
        "complete"
    } else {
        "interrupted"
    };
    input.store.update_assistant_message(
        &input.session_id,
        input.assistant_seq,
        status,
        Some(&answer),
        None,
    )?;
    emitter.emit(AgentEvent::ScopeSealed {
        reason: reason.to_owned(),
    });
    input.store.seal_agent_scope(&scope_id, "sealed", reason)?;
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
    })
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

/// Runs the sidecar request/poll loop, returning `(seal reason, reply text)`.
fn run_sidecar_turn(
    manager: &OpencodeManager,
    input: &OpencodeTurnInput,
    emitter: &mut Emitter,
) -> anyhow::Result<(&'static str, String)> {
    let tracer = emitter.tracer.clone();
    let trace = |stage: &str, message: String, data: Option<Value>| {
        if let Some(tracer) = tracer.as_deref() {
            tracer.record(stage, message, data);
        }
    };
    let started = Instant::now();
    let sidecar =
        manager.ensure_sidecar(&input.project_scope_id, &input.root, &input.mcp_base_url)?;
    let client = OpenCodeClient::new(sidecar.base_url.clone());
    let session_id = ensure_session(
        &client,
        &input.store,
        &input.session_id,
        &format!("fnscope {}", input.project_scope_id),
        &input.root,
        tracer.as_deref(),
    )?;
    let baseline = client.message_ids(&session_id)?;
    trace(
        "turn.baseline",
        format!("session={session_id} existingMessages={}", baseline.len()),
        Some(json!({ "opencodeSessionId": session_id, "existingMessages": baseline.len() })),
    );
    let prompt = compose_prompt(&input.context, &input.question, &input.mode);
    let mut body = json!({
        "parts": [{ "type": "text", "text": prompt }],
        "agent": manager.settings.agent,
    });
    if let Some((provider, model)) = &manager.settings.model {
        body["model"] = json!({ "providerID": provider, "modelID": model });
    }
    trace(
        "prompt.send",
        format!(
            "chars={} agent={} model={}",
            prompt.chars().count(),
            manager.settings.agent,
            manager
                .settings
                .model
                .as_ref()
                .map(|(provider, model)| format!("{provider}/{model}"))
                .unwrap_or_else(|| "default".to_owned())
        ),
        Some(json!({
            "opencodeSessionId": session_id,
            "promptChars": prompt.chars().count(),
            "agent": manager.settings.agent,
            "model": manager.settings.model,
        })),
    );
    let (status, response) =
        client.post_json(&format!("/session/{session_id}/prompt_async"), &body)?;
    if status >= 400 {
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

    let mut state = TurnState::new(baseline);
    let deadline = Instant::now() + TURN_TIMEOUT;
    let mut saw_busy = false;
    let mut first_assistant_seen: Option<Instant> = None;
    let mut poll_count = 0u32;
    let mut last_fingerprint = String::new();
    let end_reason;
    std::thread::sleep(Duration::from_millis(120));
    loop {
        if input.cancel.is_cancelled() {
            trace(
                "turn.cancel",
                format!("cancelled during poll {poll_count}"),
                None,
            );
            let _ = client.abort(&session_id);
            end_reason = "cancelled";
            break;
        }
        if Instant::now() >= deadline {
            trace(
                "turn.timeout",
                format!("timed out during poll {poll_count}"),
                None,
            );
            let _ = client.abort(&session_id);
            trace(
                "turn.polls",
                format!(
                    "polls={poll_count} elapsedMs={}",
                    started.elapsed().as_millis()
                ),
                None,
            );
            return Ok((
                "error",
                "OpenCode turn timed out before the session became idle.".to_owned(),
            ));
        }
        let messages = match client.messages(&session_id) {
            Ok(messages) => messages,
            Err(error) => {
                let tail = sidecar.log_tail();
                trace(
                    "messages.failed",
                    clip_text(&error.to_string(), 400),
                    Some(
                        json!({ "error": error.to_string(), "sidecarLogTail": clip_text(&tail, 2000) }),
                    ),
                );
                return Err(anyhow::anyhow!(
                    "OpenCode messages failed: {error}; sidecar log: {}",
                    tail
                ));
            }
        };
        state.observe_messages(&messages, emitter);
        if state.has_new_assistant() && first_assistant_seen.is_none() {
            first_assistant_seen = Some(Instant::now());
        }
        poll_count += 1;
        let mut todo_count = state.tasks.len();
        if poll_count % 4 == 0 {
            if let Ok(todos) = client.todos(&session_id) {
                todo_count = todos.len();
                state.observe_todos(&todos, emitter);
            }
        }
        let busy = client.session_busy(&session_id).unwrap_or(saw_busy);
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
        } else if saw_busy {
            end_reason = "session_idle";
            break;
        } else if state.looks_complete() {
            end_reason = "looks_complete";
            break;
        } else if state.has_new_assistant()
            && state.no_running_tools()
            && first_assistant_seen.is_some_and(|seen| seen.elapsed() >= Duration::from_millis(800))
        {
            end_reason = "idle_with_reply";
            break;
        }
        std::thread::sleep(POLL_INTERVAL);
    }
    trace(
        "turn.polls",
        format!(
            "polls={poll_count} sawBusy={saw_busy} end={end_reason} elapsedMs={}",
            started.elapsed().as_millis()
        ),
        Some(json!({
            "polls": poll_count,
            "sawBusy": saw_busy,
            "endReason": end_reason,
            "elapsedMs": started.elapsed().as_millis(),
        })),
    );

    let final_messages = match client.messages(&session_id) {
        Ok(messages) => messages,
        Err(error) => {
            trace(
                "messages.final_failed",
                clip_text(&error.to_string(), 400),
                Some(json!({ "error": error.to_string() })),
            );
            Vec::new()
        }
    };
    state.observe_messages(&final_messages, emitter);
    match client.todos(&session_id) {
        Ok(todos) => state.observe_todos(&todos, emitter),
        Err(error) => trace(
            "todos.final_failed",
            clip_text(&error.to_string(), 400),
            None,
        ),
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
    Ok(("final", answer))
}

/// Builds the prompt sent to OpenCode with project context and fnscope guidance.
fn compose_prompt(context: &str, question: &str, mode: &str) -> String {
    let mut prompt = String::new();
    if !context.trim().is_empty() {
        prompt.push_str(context.trim());
        prompt.push_str("\n\n---\n");
    }
    prompt.push_str(
        "You are running inside fnscope through the `fnscope` MCP server. \
         Use the `fnscope_*` MCP tools for project state: workspace files, blueprint \
         schemas and drafts, graph search, function invocation and code generation. \
         Prefer them over duplicating state.\n",
    );
    if mode == "plan" {
        prompt.push_str("Mode: plan. Inspect and explain; do not mutate the project.\n");
    } else {
        prompt.push_str("Mode: build. You may edit the project when the request needs it.\n");
    }
    prompt.push_str("\nUser request:\n");
    prompt.push_str(question.trim());
    prompt
}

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
        let output = observation_output(Some(&parsed), &state).expect("output");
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
        let mut emitter = Emitter::new(Arc::clone(&store), "s1".to_owned());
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
            .list_agent_events("s1", 0)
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
        let mut emitter = Emitter::new(Arc::clone(&store), "s1".to_owned());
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
            .list_agent_events("s1", 0)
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
}
