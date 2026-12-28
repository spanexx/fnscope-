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

use super::details::*;
use super::extras::*;
use super::helpers::*;
use super::runtime::*;

/// Manifest protocol identifier accepted for external engine adapters.
pub const EXTERNAL_PROTOCOL: &str = "fnscope-agent-v1";
/// Upper bound for one external engine turn, matching the OpenCode turn bound.
pub(super) const EXTERNAL_TURN_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// How long cancel/timeout waiting keeps draining before killing the adapter.
pub(super) const ADAPTER_EXIT_GRACE: Duration = Duration::from_secs(2);
/// Engine ids reserved for the built-in kernel drivers.
pub(super) const RESERVED_ENGINE_IDS: [&str; 3] = ["auto", "builtin", "opencode"];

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
    pub(super) fn load(manifest: EngineManifest) -> Option<Self> {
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
    pub(super) fn descriptor(&self, active: bool) -> EngineDescriptor {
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
pub(super) fn resolve_command(command: &str) -> Option<PathBuf> {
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
    pub(super) opencode: Arc<OpencodeManager>,
    pub(super) engines_dir: PathBuf,
    pub(super) preference: RwLock<String>,
    pub(super) external: RwLock<Vec<ExternalEngine>>,
    pub(super) active_traces: Mutex<HashMap<String, Arc<Tracer>>>,
}
