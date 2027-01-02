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

use super::core::*;
use super::details::*;
use super::extras::*;
use super::runtime::*;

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
                    subagents: true,
                    read_only: true,
                },
            },
            EngineDescriptor {
                id: "opencode".to_owned(),
                name: "OpenCode".to_owned(),
                source: "opencode".to_owned(),
                version: opencode.version.clone().unwrap_or_default(),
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
        crate::agent::code_repl::evict_project(project_scope_id);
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
        crate::agent::code_repl::shutdown_all();
        self.opencode.shutdown_all();
        self.active_traces
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
        let _ = fs::remove_dir_all(env::temp_dir().join("fnscope-engines"));
    }
}

/// Sanitizes one temp path component for external engine traces/logs.
pub(super) fn sanitize_engine_component(value: &str) -> String {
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
    /// Optional viewport image data URL when the declared engine supports images.
    pub image: Option<String>,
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
pub(super) fn external_trace_path(engine_id: &str, project_scope_id: &str) -> PathBuf {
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
pub(super) fn emit_raw(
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
