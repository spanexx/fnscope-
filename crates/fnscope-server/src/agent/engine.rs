//! Agent engine kernel: a detachable registry of agent runtimes.
//!
//! fnscope owns the workspace, policy, event log and UI ("the machine"). The
//! active engine is the executive that plans and calls tools ("the OS").
//! Built-in, OpenCode and external NDJSON adapters all plug in through this
//! module so removing one never breaks fnscope.

use crate::agent::opencode::OpencodeManager;
use crate::agent::process::hide_console;
use crate::agent::run::AgentTurnResult;
use crate::agent::trace::Tracer;
use fnscope_agent::AgentEvent;
use fnscope_store::Store;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

/// Manifest protocol identifier accepted for external engine adapters.
pub const EXTERNAL_PROTOCOL: &str = "fnscope-agent-v1";
/// Upper bound for one external engine turn, matching the OpenCode turn bound.
const EXTERNAL_TURN_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// How long cancel/timeout waiting keeps draining before killing the adapter.
const ADAPTER_EXIT_GRACE: Duration = Duration::from_secs(2);
/// Engine ids reserved for the built-in kernel drivers.
const RESERVED_ENGINE_IDS: [&str; 3] = ["auto", "builtin", "opencode"];

/// What an engine can do; the UI shows gaps instead of pretending they exist.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EngineCapabilities {
    /// Streams incremental reasoning/updates while a turn is live.
    pub streaming: bool,
    /// Produces reasoning/thought rows.
    pub thoughts: bool,
    /// Routes tool approval through fnscope's permission gate.
    pub permissions: bool,
    /// Can call screen/UI tools through the shared tool gateway.
    pub ui_tools: bool,
    /// Accepts image attachments.
    pub images: bool,
    /// Can resume a durable external session across turns.
    pub resume: bool,
    /// Can spawn and report sub-agent sessions this engine exposes.
    pub subagents: bool,
    /// Honours the read-only + allowed-tools policy handed to watcher turns.
    pub read_only: bool,
}

impl Default for EngineCapabilities {
    fn default() -> Self {
        Self {
            streaming: true,
            thoughts: true,
            permissions: false,
            ui_tools: true,
            images: false,
            resume: true,
            subagents: false,
            read_only: false,
        }
    }
}

/// One engine entry exposed by `GET /api/agent/engines`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineDescriptor {
    /// Stable engine id stored in the preference (`builtin`, `opencode`, `<external id>`).
    pub id: String,
    /// Human-readable engine name.
    pub name: String,
    /// `builtin`, `opencode` or `external`.
    pub source: String,
    /// Adapter/engine version when known; empty when unknown.
    pub version: String,
    /// True for the engine currently selected for the next turn.
    pub active: bool,
    /// True when this engine can be selected and run right now.
    pub available: bool,
    /// Resolved command path when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binary: Option<String>,
    /// Why an engine is unavailable or why a preference fell back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Declared capabilities.
    pub capabilities: EngineCapabilities,
}

/// Response body for the engine registry route.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineListResponse {
    /// Effective engine id for the next turn.
    pub active: String,
    /// Saved preference (`auto`, `builtin`, `opencode` or an external id).
    pub preference: String,
    /// True when `FNSCOPE_AGENT_RUNTIME` overrides the preference.
    pub env_forced: bool,
    /// Registered engines in stable order.
    pub engines: Vec<EngineDescriptor>,
}

/// On-disk manifest declaring one external agent adapter.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EngineManifest {
    /// Stable lower-case id, e.g. `codex` or `claude-code`.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Optional adapter version string.
    #[serde(default)]
    pub version: String,
    /// Optional one-line description.
    #[serde(default)]
    pub description: String,
    /// Executable to spawn for a turn.
    pub command: String,
    /// Arguments passed to the adapter command.
    #[serde(default)]
    pub args: Vec<String>,
    /// Protocol identifier; must be `fnscope-agent-v1` when present.
    #[serde(default)]
    pub protocol: Option<String>,
    /// Declared capabilities; defaults to the NDJSON adapter defaults.
    #[serde(default)]
    pub capabilities: EngineCapabilities,
}

/// One validated external adapter loaded from the engine directory.
#[derive(Clone, Debug)]
pub struct ExternalEngine {
    /// Parsed manifest.
    pub manifest: EngineManifest,
    /// Resolved command path, when the command exists on PATH or as a path.
    pub resolved: Option<PathBuf>,
}

impl ExternalEngine {
    /// Validates and resolves one manifest.
    fn load(manifest: EngineManifest) -> Option<Self> {
        if !valid_engine_id(&manifest.id) || RESERVED_ENGINE_IDS.contains(&manifest.id.as_str()) {
            return None;
        }
        if manifest.command.trim().is_empty() {
            return None;
        }
        if let Some(protocol) = manifest.protocol.as_deref() {
            if protocol.trim() != EXTERNAL_PROTOCOL {
                return None;
            }
        }
        let resolved = resolve_command(manifest.command.trim());
        Some(Self { manifest, resolved })
    }

    /// Descriptor for this adapter.
    fn descriptor(&self, active: bool) -> EngineDescriptor {
        EngineDescriptor {
            id: self.manifest.id.clone(),
            name: if self.manifest.name.trim().is_empty() {
                self.manifest.id.clone()
            } else {
                self.manifest.name.trim().to_owned()
            },
            source: "external".to_owned(),
            version: self.manifest.version.clone(),
            active,
            available: self.resolved.is_some(),
            binary: self
                .resolved
                .as_ref()
                .map(|path| path.display().to_string()),
            reason: self
                .resolved
                .is_none()
                .then(|| format!("engine command `{}` was not found", self.manifest.command)),
            capabilities: self.manifest.capabilities.clone(),
        }
    }
}

/// True when `value` is a safe, lower-case external engine id.
pub fn valid_engine_id(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    value.len() <= 64
        && chars.all(|ch| {
            ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '-' | '_' | '.')
        })
}

/// Normalizes a saved/requested preference.
///
/// `auto`, `builtin` and `opencode` are normalized aliases; any other safe
/// engine id is preserved so external adapters can be selected by id.
pub fn normalize_preference(value: &str) -> String {
    let lowered = value.trim().to_ascii_lowercase();
    match lowered.as_str() {
        "" | "auto" => "auto".to_owned(),
        "builtin" | "rust" | "legacy" | "off" => "builtin".to_owned(),
        "opencode" | "sidecar" => "opencode".to_owned(),
        _ if valid_engine_id(&lowered) => lowered,
        _ => "auto".to_owned(),
    }
}

/// Finds an executable on PATH, applying Windows PATHEXT suffixes when needed.
fn resolve_command(command: &str) -> Option<PathBuf> {
    let path = Path::new(command);
    if path.is_absolute() || command.contains('/') || command.contains('\\') {
        return path.is_file().then(|| path.to_path_buf());
    }
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let direct = dir.join(command);
        if direct.is_file() {
            return Some(direct);
        }
        if cfg!(windows) {
            for extension in ["exe", "cmd", "bat"] {
                let candidate = dir.join(format!("{command}.{extension}"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

/// The kernel's engine registry: built-ins plus user-installed external adapters.
pub struct EngineRegistry {
    opencode: Arc<OpencodeManager>,
    engines_dir: PathBuf,
    preference: RwLock<String>,
    external: RwLock<Vec<ExternalEngine>>,
    active_traces: Mutex<HashMap<String, Arc<Tracer>>>,
}

impl EngineRegistry {
    /// Builds a registry around the process-wide OpenCode manager.
    ///
    /// `engines_dir` is the per-user directory scanned for `*.json` manifests
    /// (`<db dir>/engines` in production).
    pub fn new(opencode: Arc<OpencodeManager>, engines_dir: PathBuf) -> Self {
        let registry = Self {
            opencode,
            engines_dir,
            preference: RwLock::new("auto".to_owned()),
            external: RwLock::new(Vec::new()),
            active_traces: Mutex::new(HashMap::new()),
        };
        registry.refresh_manifests();
        registry
    }

    /// OpenCode manager for the built-in driver.
    pub fn opencode(&self) -> &Arc<OpencodeManager> {
        &self.opencode
    }

    /// Directory scanned for external manifests.
    pub fn engines_dir(&self) -> &Path {
        &self.engines_dir
    }

    /// Reloads `engines/*.json`, ignoring malformed/reserved manifests.
    pub fn refresh_manifests(&self) {
        let mut loaded: Vec<ExternalEngine> = Vec::new();
        let mut seen: HashMap<String, usize> = HashMap::new();
        if let Ok(entries) = fs::read_dir(&self.engines_dir) {
            let mut paths: Vec<PathBuf> = entries
                .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("json"))
                .collect();
            paths.sort();
            for path in paths {
                let Ok(text) = fs::read_to_string(&path) else {
                    continue;
                };
                let Ok(manifest) = serde_json::from_str::<EngineManifest>(&text) else {
                    continue;
                };
                let Some(engine) = ExternalEngine::load(manifest) else {
                    continue;
                };
                if let Some(index) = seen.get(&engine.manifest.id) {
                    loaded[*index] = engine;
                } else {
                    seen.insert(engine.manifest.id.clone(), loaded.len());
                    loaded.push(engine);
                }
            }
        }
        loaded.sort_by(|left, right| left.manifest.id.cmp(&right.manifest.id));
        *self
            .external
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = loaded;
    }

    /// Saves a new preference and mirrors the relevant choice to OpenCode.
    pub fn apply_preference(&self, preference: &str) {
        let normalized = normalize_preference(preference);
        *self
            .preference
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = normalized.clone();
        let opencode_pref = match normalized.as_str() {
            "builtin" => "builtin",
            "opencode" => "opencode",
            _ => "auto",
        };
        self.opencode.apply_preference(opencode_pref);
    }

    /// Saved preference, normalized.
    pub fn preference(&self) -> String {
        self.preference
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// True when the runtime env var forces a choice.
    pub fn env_forced(&self) -> bool {
        self.opencode.status().env_forced
    }

    /// Effective engine id for the next assistant turn.
    pub fn active_id(&self) -> String {
        let opencode = self.opencode.status();
        if opencode.env_forced {
            return if opencode.runtime == "opencode" {
                "opencode".to_owned()
            } else {
                "builtin".to_owned()
            };
        }
        let preference = self.preference();
        match preference.as_str() {
            "builtin" => "builtin".to_owned(),
            "auto" => {
                if opencode.available {
                    "opencode".to_owned()
                } else {
                    "builtin".to_owned()
                }
            }
            "opencode" => {
                if opencode.available {
                    "opencode".to_owned()
                } else {
                    "builtin".to_owned()
                }
            }
            external_id => {
                let external = self
                    .external
                    .read()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if external
                    .iter()
                    .any(|engine| engine.manifest.id == external_id)
                {
                    external_id.to_owned()
                } else if opencode.available {
                    "opencode".to_owned()
                } else {
                    "builtin".to_owned()
                }
            }
        }
    }

    /// Resolves the external adapter for one engine id, refreshing manifests once when absent.
    pub fn external(&self, id: &str) -> Option<ExternalEngine> {
        let lookup = |registry: &Self| {
            registry
                .external
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .iter()
                .find(|engine| engine.manifest.id == id)
                .cloned()
        };
        if let Some(found) = lookup(self) {
            return Some(found);
        }
        self.refresh_manifests();
        lookup(self)
    }

    /// Lists all registered engines with the active one marked.
    pub fn descriptors(&self) -> Vec<EngineDescriptor> {
        let active = self.active_id();
        let opencode = self.opencode.status();
        let mut engines = vec![
            EngineDescriptor {
                id: "builtin".to_owned(),
                name: "Built-in".to_owned(),
                source: "builtin".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                active: active == "builtin",
                available: true,
                binary: None,
                reason: None,
                capabilities: EngineCapabilities {
                    streaming: true,
                    thoughts: true,
                    permissions: true,
                    ui_tools: true,
                    images: true,
                    resume: true,
                    subagents: false,
                    read_only: true,
                },
            },
            EngineDescriptor {
                id: "opencode".to_owned(),
                name: "OpenCode".to_owned(),
                source: "opencode".to_owned(),
                version: String::new(),
                active: active == "opencode",
                available: opencode.available,
                binary: opencode
                    .available
                    .then(|| opencode.binary.clone())
                    .filter(|binary| !binary.trim().is_empty()),
                reason: opencode.reason.clone(),
                capabilities: EngineCapabilities {
                    streaming: true,
                    thoughts: true,
                    permissions: true,
                    ui_tools: true,
                    images: false,
                    resume: true,
                    subagents: true,
                    read_only: true,
                },
            },
        ];
        let external = self
            .external
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        engines.extend(
            external
                .iter()
                .map(|engine| engine.descriptor(active == engine.manifest.id)),
        );
        engines
    }

    /// Status payload for the engine registry routes.
    pub fn list(&self) -> EngineListResponse {
        EngineListResponse {
            active: self.active_id(),
            preference: self.preference(),
            env_forced: self.env_forced(),
            engines: self.descriptors(),
        }
    }

    /// Registers the active tracer for one project scope so the MCP bridge can trace calls.
    pub fn set_active_tracer(&self, project_scope_id: &str, tracer: Arc<Tracer>) {
        self.active_traces
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(project_scope_id.to_owned(), tracer);
    }

    /// Removes the active tracer for one project scope.
    pub fn clear_active_tracer(&self, project_scope_id: &str) {
        self.active_traces
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(project_scope_id);
    }

    /// Returns the tracer for a live turn on one project scope.
    pub fn active_tracer(&self, project_scope_id: &str) -> Option<Arc<Tracer>> {
        self.active_traces
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(project_scope_id)
            .cloned()
    }

    /// Kills/removes any engine state bound to one project scope (scope delete).
    pub fn cleanup_project(&self, project_scope_id: &str) {
        self.opencode.cleanup_project(project_scope_id);
        self.clear_active_tracer(project_scope_id);
        let root = env::temp_dir().join("fnscope-engines");
        let safe_project = sanitize_engine_component(project_scope_id);
        if let Ok(entries) = fs::read_dir(&root) {
            for entry in entries.flatten() {
                let _ = fs::remove_dir_all(entry.path().join(&safe_project));
            }
        }
    }

    /// Stops every engine process and removes per-engine temp state (server shutdown).
    pub fn shutdown_all(&self) {
        self.opencode.shutdown_all();
        self.active_traces
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
        let _ = fs::remove_dir_all(env::temp_dir().join("fnscope-engines"));
    }
}

/// Sanitizes one temp path component for external engine traces/logs.
fn sanitize_engine_component(value: &str) -> String {
    let out: String = value
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if out.is_empty() {
        "_".to_owned()
    } else {
        out
    }
}

/// Removes stale external-engine temp directories older than `max_age`.
pub fn prune_stale_engines(max_age: Duration) -> usize {
    let root = env::temp_dir().join("fnscope-engines");
    let Ok(entries) = fs::read_dir(&root) else {
        return 0;
    };
    let now = std::time::SystemTime::now();
    let mut removed = 0usize;
    for engine_dir in entries.flatten() {
        let Ok(projects) = fs::read_dir(engine_dir.path()) else {
            continue;
        };
        for project in projects.flatten() {
            let path = project.path();
            let modified = project
                .metadata()
                .and_then(|metadata| metadata.modified())
                .unwrap_or(now);
            if now.duration_since(modified).unwrap_or_default() >= max_age
                && fs::remove_dir_all(&path).is_ok()
            {
                removed += 1;
            }
        }
    }
    removed
}

/// Inputs for one external engine turn.
pub struct ExternalTurnInput<'a> {
    /// Shared store for events/messages/session bindings.
    pub store: Arc<Store>,
    /// fnscope assistant session id.
    pub session_id: String,
    /// Assistant message seq / execution scope number.
    pub assistant_seq: i64,
    /// Project scope id used by the MCP endpoint.
    pub project_scope_id: String,
    /// Local fnscope server base URL hosting MCP.
    pub mcp_base_url: String,
    /// Project root (adapter cwd).
    pub root: PathBuf,
    /// `plan` or `build`.
    pub mode: String,
    /// `full` or `limited`.
    pub access: String,
    /// User question.
    pub question: String,
    /// Rendered project context.
    pub context: String,
    /// Cooperative cancel flag.
    pub cancel: fnscope_agent::CancelToken,
    /// Transport used for the comparison arm (`mcp` or `cli`); defaults to `mcp`.
    pub tool_transport: Option<String>,
    /// Registered adapter.
    pub engine: &'a ExternalEngine,
    /// Hard read-only flag for watcher turns; the adapter must declare `readOnly`.
    pub read_only: bool,
    /// Allowed tool names handed to a watcher turn; empty lets the adapter use its defaults.
    pub allowed_tools: Vec<String>,
    /// Watcher id when this turn belongs to a watcher; binds the MCP URL to its read-only policy.
    pub watcher_id: Option<String>,
    /// Parent session id reported to the adapter, when the turn is a child.
    pub parent_session_id: Option<String>,
    /// Parent action id reported to the adapter, when the turn is a child.
    pub parent_action_id: Option<String>,
    /// Coordinator that syncs external edits before sealing; tests may omit it.
    pub(crate) rescan: Option<Arc<crate::rescan::RescanCoordinator>>,
}

/// Last-resort trace log path for an external adapter turn.
fn external_trace_path(engine_id: &str, project_scope_id: &str) -> PathBuf {
    let safe = |value: &str| -> String {
        value
            .chars()
            .map(|ch| {
                if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
                    ch
                } else {
                    '_'
                }
            })
            .collect()
    };
    env::temp_dir()
        .join("fnscope-engines")
        .join(safe(engine_id))
        .join(safe(project_scope_id))
        .join("fnscope-trace.log")
}

/// Appends one raw event payload and broadcasts it like the controller's sink.
fn emit_raw(
    store: &Store,
    tracer: &Tracer,
    session_id: &str,
    scope_id: &str,
    kind: &str,
    call_id: Option<&str>,
    payload: &Value,
    wrote: &mut bool,
) -> anyhow::Result<()> {
    if kind.trim().is_empty() {
        return Ok(());
    }
    if kind == "WorkspaceInvalidated" {
        *wrote = true;
    }
    let stored =
        store.append_agent_event(session_id, scope_id, kind, call_id, &payload.to_string())?;
    tracer.record(
        "event",
        format!("{} seq={}", stored.kind, stored.seq),
        Some(json!({ "kind": stored.kind, "seq": stored.seq, "callId": stored.call_id })),
    );
    crate::agent::stream::publish(session_id, &stored);
    Ok(())
}

/// Kills an adapter process, escalating only if it ignores a bounded wait.
fn kill_adapter(child: &mut Child) {
    let _ = child.kill();
    let deadline = Instant::now() + ADAPTER_EXIT_GRACE;
    while Instant::now() < deadline {
        if let Ok(Some(_)) = child.try_wait() {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let _ = child.wait();
}

/// Runs one turn through an external NDJSON engine adapter.
pub fn run_external_turn(
    registry: &EngineRegistry,
    input: ExternalTurnInput<'_>,
) -> anyhow::Result<AgentTurnResult> {
    let engine = input.engine;
    let engine_id = engine.manifest.id.clone();
    let started = Instant::now();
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
        input.session_id.clone(),
        scope_id.clone(),
        Some(external_trace_path(&engine_id, &input.project_scope_id)),
    ));
    tracer.record(
        "turn.start",
        format!(
            "runtime={engine_id} session={} project={} mode={} access={}",
            input.session_id, input.project_scope_id, input.mode, input.access
        ),
        Some(json!({
            "runtime": engine_id,
            "engineId": engine_id,
            "source": "external",
            "assistantSessionId": input.session_id,
            "projectScopeId": input.project_scope_id,
            "assistantSeq": input.assistant_seq,
            "root": input.root.to_string_lossy(),
            "mcpBaseUrl": input.mcp_base_url,
            "questionChars": input.question.chars().count(),
            "contextChars": input.context.chars().count(),
        })),
    );
    registry.set_active_tracer(&input.project_scope_id, Arc::clone(&tracer));
    let mut wrote = false;
    let emitted_open = emit_raw(
        &input.store,
        &tracer,
        &input.session_id,
        &scope_id,
        "ScopeOpened",
        None,
        &json!({
            "scopeId": scope_id,
            "assistantSeq": input.assistant_seq,
            "mode": input.mode,
            "title": "Execution Scope",
        }),
        &mut wrote,
    );
    if let Err(error) = emitted_open {
        registry.clear_active_tracer(&input.project_scope_id);
        return Err(error);
    }

    let outcome = drive_external_adapter(&engine_id, engine, &input, &tracer, &mut wrote);
    registry.clear_active_tracer(&input.project_scope_id);
    let (reason, answer) = match outcome {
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
                clip(&error.to_string(), 600),
                Some(json!({ "error": error.to_string() })),
            );
            (
                "error",
                format!("Agent engine `{engine_id}` failed: {error}"),
            )
        }
    };
    let status = if reason == "final" {
        "complete"
    } else {
        "interrupted"
    };
    // Adapters may have mutated files through native tools; sync before sealing.
    if wrote {
        if let Some(rescan) = input.rescan.as_ref() {
            let _ = rescan.rescan(&input.project_scope_id, "agent");
        }
    }
    input.store.update_assistant_message(
        &input.session_id,
        input.assistant_seq,
        status,
        Some(&answer),
        None,
    )?;
    input.store.set_assistant_message_meta(
        &input.session_id,
        input.assistant_seq,
        Some(&engine_id),
        None,
        Some(started.elapsed().as_millis() as i64),
    )?;
    emit_raw(
        &input.store,
        &tracer,
        &input.session_id,
        &scope_id,
        "ScopeSealed",
        None,
        &json!({ "reason": reason }),
        &mut wrote,
    )?;
    input
        .store
        .seal_agent_scope(&input.session_id, &scope_id, "sealed", reason)?;
    tracer.record(
        "turn.seal",
        format!("status={status} reason={reason} wrote={wrote}"),
        None,
    );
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
        wrote,
        model: Some(engine_id),
        usage: None,
        duration_ms: started.elapsed().as_millis() as i64,
    })
}

/// Clips one text value for a trace message.
fn clip(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        text.to_owned()
    } else {
        format!(
            "{}…",
            text.chars()
                .take(limit.saturating_sub(1))
                .collect::<String>()
        )
    }
}

/// Spawns the adapter, sends the turn request and maps its NDJSON output.
fn drive_external_adapter(
    engine_id: &str,
    engine: &ExternalEngine,
    input: &ExternalTurnInput<'_>,
    tracer: &Tracer,
    wrote: &mut bool,
) -> anyhow::Result<(&'static str, String)> {
    let program = engine.resolved.clone().ok_or_else(|| {
        anyhow::anyhow!("engine command `{}` was not found", engine.manifest.command)
    })?;
    let scope_id = format!("s{}", input.assistant_seq);
    let mcp_url = match input
        .watcher_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    {
        Some(watcher_id) => format!(
            "{}/api/scopes/{}/agent/mcp?watcher={}",
            input.mcp_base_url.trim_end_matches('/'),
            input.project_scope_id,
            watcher_id
        ),
        None => format!(
            "{}/api/scopes/{}/agent/mcp",
            input.mcp_base_url.trim_end_matches('/'),
            input.project_scope_id
        ),
    };
    let tool_transport = input
        .tool_transport
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("mcp");
    let mut command = Command::new(&program);
    command
        .args(&engine.manifest.args)
        .current_dir(&input.root)
        .env("FNSCOPE_ENGINE_ID", engine_id)
        .env("FNSCOPE_PROJECT_ROOT", &input.root)
        .env("FNSCOPE_MCP_URL", &mcp_url)
        .env("FNSCOPE_TOOL_TRANSPORT", tool_transport)
        .env(
            "FNSCOPE_CLI_COMMAND",
            env::var("FNSCOPE_CLI_COMMAND").unwrap_or_else(|_| "fnscope".to_owned()),
        )
        .env("FNSCOPE_ASSISTANT_SESSION_ID", &input.session_id)
        .env("FNSCOPE_EXECUTION_SCOPE_ID", &scope_id)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    hide_console(&mut command);
    let mut child = command.spawn().map_err(|error| {
        anyhow::anyhow!("could not start adapter `{}`: {error}", program.display())
    })?;
    tracer.record(
        "engine.spawn",
        format!("spawned pid {} ({})", child.id(), program.display()),
        None,
    );
    let stderr = child.stderr.take();
    let stderr_handle = std::thread::spawn(move || {
        let mut tail = Vec::new();
        if let Some(stderr) = stderr {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                tail.push(line);
                if tail.len() > 40 {
                    tail.remove(0);
                }
            }
        }
        tail.join("\n")
    });
    let request = json!({
        "type": "turn",
        "protocol": EXTERNAL_PROTOCOL,
        "engineId": engine_id,
        "assistantSessionId": input.session_id,
        "assistantSeq": input.assistant_seq,
        "engineScopeId": scope_id,
        "projectScopeId": input.project_scope_id,
        "question": input.question,
        "context": input.context,
        "system": crate::agent::guidance::native_guidance(&input.mode),
        "mode": input.mode,
        "access": input.access,
        "root": input.root.to_string_lossy(),
        "mcpUrl": mcp_url,
        "toolTransport": tool_transport,
        "cliCommand": env::var("FNSCOPE_CLI_COMMAND").unwrap_or_else(|_| "fnscope".to_owned()),
        "readOnly": input.read_only,
        "allowedTools": input.allowed_tools,
        "parentSessionId": input.parent_session_id,
        "parentActionId": input.parent_action_id,
    });
    if let Some(mut stdin) = child.stdin.take() {
        let line = format!("{}\n", request);
        if let Err(error) = stdin.write_all(line.as_bytes()).and_then(|_| stdin.flush()) {
            tracer.record("engine.stdin_failed", error.to_string(), None);
        }
        // Dropping stdin after the request lets one-shot adapters finish reading.
    }
    let stdout = child.stdout.take();
    let (sender, receiver) = mpsc::channel::<String>();
    let reader = std::thread::spawn(move || {
        if let Some(stdout) = stdout {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        }
    });
    let deadline = Instant::now() + EXTERNAL_TURN_TIMEOUT;
    let mut answer: Option<String> = None;
    let mut engine_error: Option<String> = None;
    let mut exited: Option<String> = None;
    let mut finish_reason = "error";
    let mut pending: Option<String> = None;
    loop {
        if input.cancel.is_cancelled() {
            finish_reason = "cancelled";
            break;
        }
        if Instant::now() >= deadline {
            engine_error = Some("external engine turn timed out before a final reply".to_owned());
            break;
        }
        let line = match pending.take() {
            Some(line) => Some(line),
            None => match receiver.recv_timeout(Duration::from_millis(100)) {
                Ok(line) => Some(line),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    exited = Some("output closed".to_owned());
                    None
                }
            },
        };
        let Some(line) = line else {
            if exited.is_some() {
                break;
            }
            continue;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let message: Value = match serde_json::from_str(trimmed) {
            Ok(value) => value,
            Err(error) => {
                tracer.record(
                    "engine.bad_line",
                    clip(trimmed, 300),
                    Some(json!({ "error": error.to_string() })),
                );
                continue;
            }
        };
        match message.get("type").and_then(Value::as_str).unwrap_or("") {
            "session" => {
                if let Some(id) = message
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|id| !id.trim().is_empty())
                {
                    let directory = message
                        .get("directory")
                        .and_then(Value::as_str)
                        .filter(|value| !value.trim().is_empty())
                        .map(str::to_owned)
                        .unwrap_or_else(|| input.root.to_string_lossy().into_owned());
                    input
                        .store
                        .set_engine_session(engine_id, &input.session_id, id, &directory)?;
                    tracer.record(
                        "session.bind",
                        format!("bound external session {id}"),
                        Some(json!({ "engineId": engine_id, "externalSessionId": id, "directory": directory })),
                    );
                }
            }
            "event" => {
                if let Some(event) = message.get("event") {
                    let kind = event
                        .get("kind")
                        .and_then(Value::as_str)
                        .or_else(|| message.get("kind").and_then(Value::as_str))
                        .unwrap_or("");
                    let call_id = event
                        .get("callId")
                        .and_then(Value::as_str)
                        .or_else(|| message.get("callId").and_then(Value::as_str));
                    let payload = event
                        .get("payload")
                        .cloned()
                        .or_else(|| message.get("payload").cloned())
                        .unwrap_or_else(|| json!({}));
                    emit_raw(
                        &input.store,
                        tracer,
                        &input.session_id,
                        &scope_id,
                        kind,
                        call_id,
                        &payload,
                        wrote,
                    )?;
                    if kind == "FinalReply" {
                        if let Some(content) = payload.get("content").and_then(Value::as_str) {
                            answer = Some(content.to_owned());
                            finish_reason = "final";
                        }
                    }
                }
            }
            "trace" => {
                let stage = message
                    .get("stage")
                    .and_then(Value::as_str)
                    .unwrap_or("engine.trace");
                let text = message.get("message").and_then(Value::as_str).unwrap_or("");
                let data = message.get("data").cloned();
                tracer.record(stage, text, data);
            }
            "final" => {
                let content = message
                    .get("content")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let _ = emit_raw(
                    &input.store,
                    tracer,
                    &input.session_id,
                    &scope_id,
                    "FinalReply",
                    None,
                    &json!({ "content": content }),
                    wrote,
                );
                answer = Some(content);
                finish_reason = "final";
                break;
            }
            "error" => {
                let message_text = message
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("external engine returned an error")
                    .to_owned();
                let _ = emit_raw(
                    &input.store,
                    tracer,
                    &input.session_id,
                    &scope_id,
                    "ActionFailed",
                    None,
                    &json!({ "callId": "engine", "error": message_text, "retryable": false }),
                    wrote,
                );
                engine_error = Some(message_text);
                break;
            }
            other => {
                tracer.record(
                    "engine.unknown_message",
                    format!("ignored type `{other}`"),
                    Some(json!({ "type": other })),
                );
            }
        }
    }
    if finish_reason != "final" {
        kill_adapter(&mut child);
    } else if !matches!(child.try_wait(), Ok(Some(_))) {
        // A final reply is authoritative; give the adapter a short moment to exit.
        let wait_deadline = Instant::now() + Duration::from_secs(1);
        while Instant::now() < wait_deadline && matches!(child.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(20));
        }
        if matches!(child.try_wait(), Ok(None)) {
            kill_adapter(&mut child);
        }
    }
    let _ = reader.join();
    let stderr_tail = stderr_handle.join().unwrap_or_default();
    if !stderr_tail.trim().is_empty() {
        tracer.record(
            "engine.stderr",
            clip(&stderr_tail, 1200),
            Some(json!({ "tail": stderr_tail })),
        );
    }
    match finish_reason {
        "final" => Ok(("final", answer.unwrap_or_default())),
        "cancelled" => Ok(("cancelled", String::new())),
        _ => {
            let reason = engine_error.unwrap_or_else(|| {
                format!(
                    "external engine `{engine_id}` ended without a final reply ({})",
                    exited.unwrap_or_else(|| "unknown exit".to_owned())
                )
            });
            let full = if stderr_tail.trim().is_empty() {
                reason
            } else {
                format!("{reason}; stderr: {}", clip(stderr_tail.trim(), 1000))
            };
            Ok(("error", full))
        }
    }
}

/// Keeps the trait-like kernel driver boundary explicit for callers.
pub trait EngineDriver {
    /// Stable engine id.
    fn id(&self) -> &str;
    /// Descriptor reported by the registry.
    fn descriptor(&self, active: bool) -> EngineDescriptor;
}

/// Built-in Rust controller driver marker.
pub struct BuiltinDriver;

impl EngineDriver for BuiltinDriver {
    fn id(&self) -> &str {
        "builtin"
    }

    fn descriptor(&self, active: bool) -> EngineDescriptor {
        EngineDescriptor {
            id: "builtin".to_owned(),
            name: "Built-in".to_owned(),
            source: "builtin".to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            active,
            available: true,
            binary: None,
            reason: None,
            capabilities: EngineCapabilities {
                streaming: true,
                thoughts: true,
                permissions: true,
                ui_tools: true,
                images: true,
                resume: true,
                subagents: false,
                read_only: true,
            },
        }
    }
}

/// Builds an `AgentEvent` payload snapshot for tests and adapters.
pub fn event_payload(event: &AgentEvent) -> Value {
    event.payload()
}

#[cfg(test)]
mod tests {
    use super::*;
    use fnscope_store::Store;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let count = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = env::temp_dir().join(format!(
            "fnscope-engine-{label}-{}-{nanos}-{count}",
            std::process::id()
        ));
        fs::create_dir_all(&root).expect("temp dir");
        root
    }

    fn registry_with_engines(root: &Path) -> EngineRegistry {
        let engines_dir = root.join("engines");
        fs::create_dir_all(&engines_dir).expect("engines dir");
        EngineRegistry::new(Arc::new(OpencodeManager::from_env()), engines_dir)
    }

    #[test]
    fn preference_normalization_accepts_external_ids() {
        assert_eq!(normalize_preference("auto"), "auto");
        assert_eq!(normalize_preference(" Builtin "), "builtin");
        assert_eq!(normalize_preference("OPENCODE"), "opencode");
        assert_eq!(normalize_preference("codex"), "codex");
        assert_eq!(normalize_preference("claude-code_2"), "claude-code_2");
        assert_eq!(normalize_preference("Bad Id!"), "auto");
        assert_eq!(normalize_preference(""), "auto");
        let long = "a".repeat(65);
        assert_eq!(normalize_preference(&long), "auto");
    }

    #[test]
    fn manifests_load_and_reserved_or_malformed_entries_are_ignored() {
        let root = temp_dir("manifests");
        let engines = root.join("engines");
        fs::create_dir_all(&engines).expect("engines");
        fs::write(
            engines.join("codex.json"),
            json!({
                "id": "codex",
                "name": "Codex CLI",
                "version": "0.1.0",
                "command": "sh",
                "args": ["-c", "true"],
                "protocol": "fnscope-agent-v1",
                "capabilities": { "streaming": true, "permissions": false }
            })
            .to_string(),
        )
        .expect("write codex");
        fs::write(
            engines.join("bad-id.json"),
            json!({ "id": "opencode", "name": "Fake", "command": "sh" }).to_string(),
        )
        .expect("write reserved");
        fs::write(engines.join("broken.json"), "{not json").expect("write broken");
        let registry = EngineRegistry::new(Arc::new(OpencodeManager::from_env()), engines.clone());
        let list = registry.list();
        let ids: Vec<&str> = list
            .engines
            .iter()
            .map(|engine| engine.id.as_str())
            .collect();
        assert_eq!(ids, vec!["builtin", "opencode", "codex"]);
        let codex = list
            .engines
            .iter()
            .find(|engine| engine.id == "codex")
            .expect("codex descriptor");
        assert_eq!(codex.name, "Codex CLI");
        assert_eq!(codex.source, "external");
        assert!(codex.available, "sh resolves on PATH");
        assert!(codex.capabilities.streaming);
        assert!(!codex.capabilities.permissions);

        // Refresh picks up newly added manifests without a restart.
        fs::write(
            engines.join("claude.json"),
            json!({ "id": "claude", "name": "Claude Code", "command": "sh" }).to_string(),
        )
        .expect("write claude");
        registry.refresh_manifests();
        assert!(registry.external("claude").is_some());
        assert_eq!(registry.active_id(), {
            // No external preference yet: auto selects OpenCode when available, else builtin.
            if registry.opencode().status().available {
                "opencode".to_owned()
            } else {
                "builtin".to_owned()
            }
        });
        registry.apply_preference("claude");
        assert_eq!(registry.preference(), "claude");
        assert_eq!(registry.active_id(), "claude");
        let active: Vec<String> = registry
            .descriptors()
            .into_iter()
            .filter(|engine| engine.active)
            .map(|engine| engine.id)
            .collect();
        assert_eq!(active, vec!["claude".to_owned()]);
    }

    #[cfg(unix)]
    #[test]
    fn external_adapter_turn_streams_events_session_and_final() {
        let root = temp_dir("external-adapter");
        let engines = root.join("engines");
        fs::create_dir_all(&engines).expect("engines");
        let script = root.join("adapter.sh");
        fs::write(
            &script,
            r#"#!/bin/sh
echo started > /tmp/adapter_started.txt
read line
case "$line" in
  *'"system":"You are fnscope'*'Mode: build'*) ;;
  *) printf '%s\n' '{"type":"error","message":"missing native system guidance"}'; exit 0;;
esac
case "$line" in
  *'"toolTransport":"mcp"'*) ;;
  *) printf '%s\n' '{"type":"error","message":"missing tool transport"}'; exit 0;;
esac
case "$line" in
  *'"allowedTools":[]'*) ;;
  *) printf '%s\n' '{"type":"error","message":"missing allowedTools"}'; exit 0;;
esac
case "$line" in
  *'"parentActionId":null'*'"parentSessionId":null'*'"readOnly":false'*) ;;
  *) printf '%s\n' '{"type":"error","message":"missing watcher policy fields"}'; exit 0;;
esac
printf '%s\n' '{"type":"trace","stage":"adapter.start","message":"adapter saw turn"}'
printf '%s\n' '{"type":"session","id":"thread_42"}'
printf '%s\n' '{"type":"event","event":{"kind":"ThoughtDelta","payload":{"step":1,"text":"Think"}}}'
printf '%s\n' '{"type":"event","event":{"kind":"ThoughtCompleted","payload":{"step":1,"durationMs":5,"summary":"Think","fullText":"Think hard"}}}'
printf '%s\n' '{"type":"event","event":{"kind":"ActionProposed","callId":"call-1","payload":{"callId":"call-1","tool":"fnscope_workspace_read_file","argsPreview":"{}","risk":"unknown"}}}'
printf '%s\n' '{"type":"event","event":{"kind":"Observation","callId":"call-1","payload":{"callId":"call-1","ok":true,"summary":"read","simulated":false}}}'
printf '%s\n' '{"type":"final","content":"external done"}'
"#,
        )
        .expect("write adapter");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = fs::metadata(&script).expect("meta").permissions();
            permissions.set_mode(0o755);
            fs::set_permissions(&script, permissions).expect("chmod");
        }
        fs::write(
            engines.join("mock.json"),
            json!({
                "id": "mock",
                "name": "Mock Agent",
                "command": script.to_string_lossy(),
                "args": [],
                "protocol": "fnscope-agent-v1"
            })
            .to_string(),
        )
        .expect("write manifest");
        let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
        let session = store
            .get_or_create_assistant_session(&root.to_string_lossy())
            .expect("session");
        let placeholder = store
            .append_assistant_message(&session.id, "assistant", "", "streaming", None, None)
            .expect("placeholder");
        let registry = EngineRegistry::new(Arc::new(OpencodeManager::from_env()), engines.clone());
        let engine = registry.external("mock").expect("manifest");
        let result = run_external_turn(
            &registry,
            ExternalTurnInput {
                store: Arc::clone(&store),
                session_id: session.id.clone(),
                assistant_seq: placeholder.seq,
                project_scope_id: "project-test".to_owned(),
                mcp_base_url: "http://127.0.0.1:9999".to_owned(),
                root: root.clone(),
                mode: "build".to_owned(),
                access: "full".to_owned(),
                question: "do it".to_owned(),
                context: String::new(),
                cancel: fnscope_agent::CancelToken::new(),
                tool_transport: None,
                engine: &engine,
                read_only: false,
                allowed_tools: Vec::new(),
                watcher_id: None,
                parent_session_id: None,
                parent_action_id: None,
                rescan: None,
            },
        )
        .expect("external turn");
        assert_eq!(result.status, "complete");
        assert_eq!(result.answer, "external done");
        assert_eq!(result.reason, "final");
        assert_eq!(
            store
                .engine_session_id("mock", &session.id)
                .expect("binding"),
            Some("thread_42".to_owned())
        );
        let events = store
            .list_agent_events(&session.id, &result.scope_id, 0)
            .expect("events");
        let kinds: Vec<&str> = events.iter().map(|event| event.kind.as_str()).collect();
        assert!(kinds.contains(&"ScopeOpened"));
        assert!(kinds.contains(&"ThoughtDelta"));
        assert!(kinds.contains(&"ActionProposed"));
        assert!(kinds.contains(&"Observation"));
        assert!(kinds.contains(&"FinalReply"));
        assert!(kinds.contains(&"ScopeSealed"));
        let traces = store
            .list_agent_traces(&session.id, &result.scope_id, 0)
            .expect("traces");
        assert!(traces.iter().any(|trace| trace.stage == "adapter.start"));
        assert!(traces.iter().any(|trace| trace.stage == "session.bind"));
        assert!(traces
            .iter()
            .any(|trace| trace.stage == "turn.start" && trace.message.contains("runtime=mock")));
        assert!(registry.active_tracer("project-test").is_none());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn active_tracer_registry_is_per_project_scope() {
        let root = temp_dir("active-tracer");
        let registry = registry_with_engines(&root);
        let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
        let session = store
            .get_or_create_assistant_session(&root.to_string_lossy())
            .expect("session");
        store
            .open_agent_scope("s1", &session.id, 1, None, "build", "Execution Scope")
            .expect("scope");
        let tracer = Arc::new(Tracer::new(
            Arc::clone(&store),
            session.id.clone(),
            "s1",
            None,
        ));
        registry.set_active_tracer("project-a", Arc::clone(&tracer));
        assert!(registry.active_tracer("project-a").is_some());
        assert!(registry.active_tracer("project-b").is_none());
        registry.clear_active_tracer("project-a");
        assert!(registry.active_tracer("project-a").is_none());
        let _ = fs::remove_dir_all(&root);
    }
}
