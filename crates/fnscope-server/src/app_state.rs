use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use crate::*;
use axum::body::{Body, Bytes};
use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, Path as AxumPath, Query, Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use base64::Engine as _;
use fnscope_model::{
    DraftFnRecord, FnGraph, FnRecord, InvokeRequest, InvokeResponse, ProjectBlueprint,
    SchemaRecord, TraceEntry,
};
use fnscope_store::{
    CreateDraftOutcome, CreateSchemaOutcome, DeleteDraftOutcome, DeleteSchemaOutcome,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio_stream::wrappers::errors::BroadcastStreamRecvError;
use tokio_stream::wrappers::{BroadcastStream, ReceiverStream};
use tokio_stream::StreamExt as _;

/// Handler state shared by all routes; cheaply cloned behind an `Arc`.
pub(crate) struct AppState {
    /// Scope registry plus its validated-manifest cache.
    pub(crate) registry: Arc<workspace::ScopeRegistry>,
    /// Address the listener was configured with, used by the Host/Origin guard.
    pub(crate) bind: SocketAddr,
    /// Caps how many live language processes one server may run concurrently.
    pub(crate) runner_slots: Arc<tokio::sync::Semaphore>,
    /// Effective AI provider settings and the backend built from them.
    pub(crate) ai: RwLock<AiRuntime>,
    /// Local `ai.json` path shared with the CLI.
    pub(crate) ai_config_path: PathBuf,
    /// Detached PTY sessions shared by the browser and desktop shells.
    pub(crate) terminal: Arc<terminal::SessionRegistry>,
    /// Live agent turns, so a stop or a project delete can cancel them.
    pub(crate) runs: Arc<agent::runs::AgentRuns>,
    /// Server-owned assistant turn controller: one active turn per conversation.
    pub(crate) turns: Arc<agent::turns::TurnController>,
    /// Runtime-composed UI transport; `None` uses the default loopback SSE bridge.
    pub(crate) ui_bridge: RwLock<Option<Arc<dyn agent::ui_bridge::UiBridgeTransport>>>,
    /// Optional OpenCode sidecar runtime selected by `FNSCOPE_AGENT_RUNTIME=opencode`.
    pub(crate) opencode: Arc<agent::opencode::OpencodeManager>,
    /// Agent engine kernel: built-in, OpenCode and external adapters.
    pub(crate) engines: Arc<agent::engine::EngineRegistry>,
    /// Single-flight rescan coordinator shared by every graph-changing trigger.
    pub(crate) rescan: Arc<rescan::RescanCoordinator>,
    /// Human presence clock and pending auto-continue countdowns per project.
    pub(crate) watcher_presence: Arc<watchers::WatcherPresence>,
    /// Effective watcher cadence/budget policy captured from env at startup.
    pub(crate) watcher_budget: RwLock<watchers::WatcherBudgetPolicy>,
    /// Server-owned session runtime: durable pending inbox and single-flight pumps.
    pub(crate) sessions: Arc<session::SessionRuntime>,
    /// Per-project serialization for detached post-seal watcher wake cycles.
    pub(crate) watcher_wakes:
        std::sync::Mutex<std::collections::HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// Per-install daemon bearer token; `None` keeps the embedded server tokenless.
    pub(crate) auth_token: RwLock<Option<String>>,
}

/// Runtime AI state; saving settings replaces it without restarting the server.
pub(crate) struct AiRuntime {
    /// Effective values shown in the setup panel.
    pub(crate) settings: ai_settings::AiSettings,
    /// Model backend, absent when no key or local endpoint is configured.
    pub(crate) backend: Option<Arc<dyn assistant::AssistantBackend>>,
    /// A malformed saved file; the panel can still be opened and reset.
    pub(crate) error: Option<String>,
}

impl AppState {
    /// Builds state for a workspace, keeping the configured listener address for host checks.
    pub(crate) fn new(config: workspace::WorkspaceConfig) -> Self {
        let bind = config.bind;
        let ai_config_path = ai_settings::config_path(config.db_path.as_deref());
        let ai = load_ai_runtime(&ai_config_path);
        let opencode = Arc::new(agent::opencode::OpencodeManager::from_env());
        let engines_dir = ai_config_path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(|parent| parent.join("engines"))
            .unwrap_or_else(|| PathBuf::from("engines"));
        let engines = Arc::new(agent::engine::EngineRegistry::new(
            Arc::clone(&opencode),
            engines_dir.clone(),
        ));
        opencode.set_engine_dir(&engines_dir);
        engines.apply_preference(&ai.settings.agent_runtime);
        opencode.apply_tool_mode(&ai.settings.tool_mode);
        let registry = Arc::new(workspace::ScopeRegistry::new(config));
        let turns = Arc::new(agent::turns::TurnController::new(registry.store()));
        let rescan = rescan::RescanCoordinator::new(registry.store(), Arc::clone(&registry));
        let watcher_presence = Arc::new(watchers::WatcherPresence::new());
        if let Some(store) = registry.store() {
            let _ = store.compact_if_needed(fnscope_store::DEFAULT_COMPACT_MIN_FREE_BYTES);
            if let Ok(claims) =
                store.expire_all_active_watcher_claims("server restarted before dispatch")
            {
                for claim in claims {
                    watcher_presence.record_stop(
                        &claim.project_scope_id,
                        &claim.source_watcher_id,
                        "expired",
                        "Auto-continue expired: the server restarted before this prompt dispatched.",
                    );
                }
            }
        }
        Self {
            registry,
            bind,
            runner_slots: Arc::new(tokio::sync::Semaphore::new(workspace::MAX_RUNNER_RUNS)),
            ai: RwLock::new(ai),
            ai_config_path,
            terminal: Arc::new(terminal::SessionRegistry::new()),
            runs: Arc::new(agent::runs::AgentRuns::new()),
            turns,
            ui_bridge: RwLock::new(None),
            opencode,
            engines,
            rescan,
            watcher_presence,
            watcher_budget: RwLock::new(watchers::WatcherBudgetPolicy::from_env()),
            sessions: Arc::new(session::SessionRuntime::new()),
            watcher_wakes: std::sync::Mutex::new(std::collections::HashMap::new()),
            auth_token: RwLock::new(None),
        }
    }

    /// Returns the runtime-composed UI transport, when an embedding installed one.
    pub(crate) fn ui_bridge(&self) -> Option<Arc<dyn agent::ui_bridge::UiBridgeTransport>> {
        self.ui_bridge
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Installs a runtime UI transport without touching handlers or the agent loop.
    pub(crate) fn set_ui_bridge(&self, bridge: Arc<dyn agent::ui_bridge::UiBridgeTransport>) {
        *self
            .ui_bridge
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(bridge);
    }
}

/// Loads saved or environment settings and builds the matching assistant backend.
pub(crate) fn load_ai_runtime(path: &Path) -> AiRuntime {
    match ai_settings::effective(path) {
        Ok(settings) => {
            let backend = assistant::OpenAiAssistant::from_provider(
                &settings.base_url,
                &settings.model,
                settings.api_key.as_deref(),
            )
            .map(|backend| backend.with_thinking(&settings.thinking))
            .map(|backend| Arc::new(backend) as Arc<dyn assistant::AssistantBackend>);
            AiRuntime {
                settings,
                backend,
                error: None,
            }
        }
        Err(error) => AiRuntime {
            settings: ai_settings::defaults(),
            backend: None,
            error: Some(error),
        },
    }
}
