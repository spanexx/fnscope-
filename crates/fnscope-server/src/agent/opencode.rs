//! OpenCode sidecar runtime: one OpenCode server per project scope, one session
//! per fnscope conversation, and our native MCP tool catalog as its tool surface.
//!
//! This module owns process lifecycle, session mapping and OpenCode message polling.
//! It reuses the existing `AgentEvent` store/broadcast stream so the browser drawer
//! and exports keep working unchanged.

use crate::agent::run::AgentTurnResult;
use crate::agent::stream;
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
}

impl OpencodeManager {
    /// Builds a manager from the current process environment.
    pub fn from_env() -> Self {
        Self {
            settings: OpencodeSettings::from_env(),
            preference: Mutex::new("auto".to_owned()),
            sidecars: Mutex::new(HashMap::new()),
        }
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
        if let Some(sidecar) = sidecars.get(project_scope_id) {
            if sidecar.is_alive() {
                return Ok(Arc::clone(sidecar));
            }
            sidecars.remove(project_scope_id);
        }
        let sidecar = Arc::new(spawn_sidecar(
            &self.settings,
            project_scope_id,
            root,
            mcp_base_url,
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
) -> anyhow::Result<Sidecar> {
    let port = free_port()?;
    let directory = env::temp_dir()
        .join("fnscope-opencode")
        .join(sanitize_component(project_scope_id));
    fs::create_dir_all(&directory)?;
    let config_path = directory.join("opencode.json");
    let log_path = directory.join("opencode.log");
    write_opencode_config(&config_path, project_scope_id, mcp_base_url)?;
    let log = File::create(&log_path)?;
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
            anyhow::anyhow!(
                "could not start OpenCode sidecar `{}`: {error}",
                settings.opencode_bin.display()
            )
        })?;
    let base_url = format!("http://127.0.0.1:{port}");
    let health_agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(1)))
        .http_status_as_error(false)
        .build();
    let health_agent = ureq::Agent::new_with_config(health_agent);
    let mut child = child;
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut healthy = false;
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(status)) => {
                let tail = fs::read_to_string(&log_path).unwrap_or_default();
                anyhow::bail!(
                    "OpenCode sidecar exited during startup ({status}): {}",
                    tail.trim()
                );
            }
            Ok(None) => {}
            Err(error) => anyhow::bail!("OpenCode sidecar wait failed: {error}"),
        }
        let url = format!("{base_url}/global/health");
        if let Ok(mut response) = health_agent.get(&url).call() {
            if response.status().as_u16() == 200 {
                let body = response.body_mut().read_to_string().unwrap_or_default();
                if serde_json::from_str::<Value>(&body)
                    .ok()
                    .and_then(|value| value.get("healthy").and_then(Value::as_bool))
                    == Some(true)
                {
                    healthy = true;
                    break;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    if !healthy {
        let _ = child.kill();
        let _ = child.wait();
        let tail = fs::read_to_string(&log_path).unwrap_or_default();
        let _ = fs::remove_file(&config_path);
        anyhow::bail!(
            "OpenCode sidecar did not become healthy at {base_url}: {}",
            tail.trim()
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
) -> anyhow::Result<String> {
    if let Some(existing) = store.opencode_session_id(assistant_session_id)? {
        let (status, _) = client.get_json(&format!("/session/{existing}"))?;
        if status == 200 {
            return Ok(existing);
        }
    }
    let (status, body) = client.post_json("/session", &json!({ "title": title }))?;
    if status != 200 {
        anyhow::bail!("OpenCode session create failed (HTTP {status}): {body}");
    }
    let id = body
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.trim().is_empty())
        .ok_or_else(|| anyhow::anyhow!("OpenCode session response had no id: {body}"))?
        .to_owned();
    store.set_opencode_session(assistant_session_id, &id, &directory.to_string_lossy())?;
    Ok(id)
}

/// Persists then broadcasts one controller-shaped event for this scope.
struct Emitter {
    store: Arc<Store>,
    scope_id: String,
    error: Option<String>,
    wrote: bool,
}

impl Emitter {
    fn new(store: Arc<Store>, scope_id: String) -> Self {
        Self {
            store,
            scope_id,
            error: None,
            wrote: false,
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
            Ok(stored) => stream::publish(&stored),
            Err(error) => {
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

/// True when a tool name mutates workspace files or blueprint state.
fn tool_is_mutating(tool: &str) -> bool {
    let lower = tool.to_ascii_lowercase();
    [
        "write", "patch", "upsert", "delete", "generate", "create", "scan", "apply",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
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

/// Summarizes a tool result for the scope's observation row.
fn tool_summary(tool: &str, state: &Value) -> String {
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
        .map(|output| output.lines().map(str::trim).find(|line| !line.is_empty()))
        .flatten()
        .filter(|line| !line.is_empty());
    match preview {
        Some(line) if line.chars().count() <= 120 => format!("{tool}: {line}"),
        Some(line) => format!("{tool}: {}…", line.chars().take(119).collect::<String>()),
        None => format!("{tool} completed"),
    }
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
    thought_done: bool,
    finished: bool,
    reasoning_text: String,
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
    started_at: Instant,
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
            started_at: Instant::now(),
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
        if step.thought_done {
            return;
        }
        step.thought_done = true;
        let text = if step.reasoning_text.trim().is_empty() {
            "Thinking".to_owned()
        } else {
            step.reasoning_text.clone()
        };
        let step_number = step.step;
        let summary = summarize_thought(&text);
        let elapsed = duration_ms.unwrap_or_else(|| self.started_at.elapsed().as_millis() as u64);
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
                        ..StepTrack::default()
                    },
                );
                emitter.emit(AgentEvent::StepStarted {
                    step: step_number,
                    max_steps: 24,
                });
                emitter.emit(AgentEvent::ThoughtStarted { step: step_number });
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
                        if let Some(step) = self.steps.get_mut(message_id) {
                            if !text.is_empty() {
                                step.reasoning_text = text.to_owned();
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
                                tool: tool.clone(),
                                args_preview: preview,
                                args: Some(input.clone()),
                                risk: "unknown".to_owned(),
                                reason: None,
                            });
                            emitter.emit(AgentEvent::ActionStarted {
                                call_id: call_id.clone(),
                                label: tool.clone(),
                            });
                        }
                        if !track.observed && status == "completed" {
                            track.observed = true;
                            let output = match state.get("output") {
                                Some(Value::String(text)) => text.clone(),
                                Some(Value::Null) | None => String::new(),
                                Some(other) => other.to_string(),
                            };
                            let duration = match (
                                state.pointer("/time/start").and_then(Value::as_u64),
                                state.pointer("/time/end").and_then(Value::as_u64),
                            ) {
                                (Some(start), Some(end)) => Some(end.saturating_sub(start)),
                                _ => None,
                            };
                            let summary = tool_summary(&tool, &state);
                            emitter.emit(AgentEvent::Observation {
                                call_id: call_id.clone(),
                                ok: true,
                                summary,
                                simulated: false,
                                duration_ms: duration,
                                child_scope_id: None,
                                output: (!output.is_empty()).then_some(output),
                            });
                            if tool_is_mutating(&tool) {
                                emitter
                                    .emit(AgentEvent::WorkspaceInvalidated { paths: Vec::new() });
                            }
                        }
                        if !track.observed && status == "error" {
                            track.observed = true;
                            let error = state
                                .get("error")
                                .map(|value| match value {
                                    Value::String(text) => text.clone(),
                                    other => other.to_string(),
                                })
                                .filter(|text| !text.trim().is_empty())
                                .unwrap_or_else(|| format!("{tool} failed"));
                            emitter.emit(AgentEvent::ActionFailed {
                                call_id: call_id.clone(),
                                error,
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
    let mut emitter = Emitter::new(Arc::clone(&input.store), scope_id.clone());
    emitter.emit(AgentEvent::ScopeOpened {
        scope_id: scope_id.clone(),
        assistant_seq: input.assistant_seq,
        mode: input.mode.clone(),
        title: "Execution Scope".to_owned(),
    });

    let result = run_sidecar_turn(manager, &input, &mut emitter);
    let (reason, answer) = match result {
        Ok((reason, answer)) => (reason, answer),
        Err(error) => ("error", format!("OpenCode sidecar failed: {error}")),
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
    if let Some(error) = emitter.error.clone() {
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

/// Runs the sidecar request/poll loop, returning `(seal reason, reply text)`.
fn run_sidecar_turn(
    manager: &OpencodeManager,
    input: &OpencodeTurnInput,
    emitter: &mut Emitter,
) -> anyhow::Result<(&'static str, String)> {
    let sidecar =
        manager.ensure_sidecar(&input.project_scope_id, &input.root, &input.mcp_base_url)?;
    let client = OpenCodeClient::new(sidecar.base_url.clone());
    let session_id = ensure_session(
        &client,
        &input.store,
        &input.session_id,
        &format!("fnscope {}", input.project_scope_id),
        &input.root,
    )?;
    let baseline = client.message_ids(&session_id)?;
    let prompt = compose_prompt(&input.context, &input.question, &input.mode);
    let mut body = json!({
        "parts": [{ "type": "text", "text": prompt }],
        "agent": manager.settings.agent,
    });
    if let Some((provider, model)) = &manager.settings.model {
        body["model"] = json!({ "providerID": provider, "modelID": model });
    }
    let (status, response) =
        client.post_json(&format!("/session/{session_id}/prompt_async"), &body)?;
    if status >= 400 {
        anyhow::bail!(
            "OpenCode prompt failed (HTTP {status}): {}",
            response.get("text").cloned().unwrap_or(response)
        );
    }

    let mut state = TurnState::new(baseline);
    let deadline = Instant::now() + TURN_TIMEOUT;
    let mut saw_busy = false;
    let mut first_assistant_seen: Option<Instant> = None;
    let mut poll_count = 0u32;
    std::thread::sleep(Duration::from_millis(120));
    loop {
        if input.cancel.is_cancelled() {
            let _ = client.abort(&session_id);
            return Ok(("cancelled", String::new()));
        }
        if Instant::now() >= deadline {
            let _ = client.abort(&session_id);
            return Ok((
                "error",
                "OpenCode turn timed out before the session became idle.".to_owned(),
            ));
        }
        let messages = client.messages(&session_id).map_err(|error| {
            anyhow::anyhow!(
                "OpenCode messages failed: {error}; sidecar log: {}",
                sidecar.log_tail()
            )
        })?;
        state.observe_messages(&messages, emitter);
        if state.has_new_assistant() && first_assistant_seen.is_none() {
            first_assistant_seen = Some(Instant::now());
        }
        poll_count += 1;
        if poll_count % 4 == 0 {
            if let Ok(todos) = client.todos(&session_id) {
                state.observe_todos(&todos, emitter);
            }
        }
        let busy = client.session_busy(&session_id).unwrap_or(saw_busy);
        if busy {
            saw_busy = true;
        } else if saw_busy
            || state.looks_complete()
            || (state.has_new_assistant()
                && state.no_running_tools()
                && first_assistant_seen
                    .is_some_and(|seen| seen.elapsed() >= Duration::from_millis(800)))
        {
            break;
        }
        std::thread::sleep(POLL_INTERVAL);
    }

    let final_messages = client.messages(&session_id).unwrap_or_default();
    state.observe_messages(&final_messages, emitter);
    if let Ok(todos) = client.todos(&session_id) {
        state.observe_todos(&todos, emitter);
    }
    let answer = state.finish(emitter);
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
        assert!(tool_is_mutating("fnscope_workspace_write_file"));
        assert!(tool_is_mutating("fnscope_blueprint_upsertSchema"));
        assert!(!tool_is_mutating("fnscope_workspace_read_file"));
        assert!(!tool_is_mutating("fnscope_workspace_searchFunctions"));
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
