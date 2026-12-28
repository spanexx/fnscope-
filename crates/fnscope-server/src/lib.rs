//! Local HTTP server that serves the embedded explorer UI and the JSON/invoke APIs.
//!
//! The manifest is re-read on every request so a file watcher's regenerated graph
//! becomes visible without restarting the server. All handlers are total: a missing
//! or corrupt manifest produces a JSON error response instead of a panic.

use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

#[cfg(test)]
use std::process::Command;
#[cfg(test)]
use std::time::{SystemTime, UNIX_EPOCH};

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

pub mod agent;
pub mod ai_settings;
mod annotations;
pub mod assistant;
pub mod assistant_memory;
mod blueprint_inspect;
mod changes;
mod context_refs;
pub mod env_probe;
mod goals;
mod rescan;
mod runner;
mod session;
mod symbols;
mod terminal;
mod types;
mod voice;
mod watcher;
mod watchers;
mod workspace;

pub use workspace::{
    is_valid_scope_id, project_names, scope_id_for_root, serve_workspace, serve_workspace_with,
    stored_workspace_config, validate_workspace_config, workspace_router, LanguageCount,
    ScopeConfig, ScopeDescriptor, ScopeList, WorkspaceConfig, WorkspaceServer, DEFAULT_SCOPE,
};

/// Policy for the embedded shell and bundles; the UI is fully local and loads no remote asset.
const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; script-src 'self'; \
     style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; \
     connect-src 'self'; worker-src 'none'; base-uri 'none'; frame-ancestors 'none'; \
     form-action 'none'";

/// Explorer shell embedded at build time; the UI job replaces the placeholder file.
pub const INDEX_HTML: &str = include_str!("../../../ui/dist/index.html");
/// Pre-paint palette bootstrap; external so the CSP can stay inline-free.
pub const THEME_JS: &str = include_str!("../../../ui/dist/theme.js");
/// Bundled application script embedded at build time.
pub const APP_JS: &str = include_str!("../../../ui/dist/app.js");
/// Compiled stylesheet embedded at build time.
pub const APP_CSS: &str = include_str!("../../../ui/dist/app.css");

/// Chooses how `/api/invoke` answers: deterministic replay or a live language harness.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InvokeMode {
    /// Build a trace from the manifest's steps without executing any code.
    Simulate,
    /// Execute the named export in Node and report the observed result.
    Node,
    /// Execute the named function in Python and report the observed result.
    Python,
    /// Execute the named function in Go and report the observed result.
    Go,
    /// Execute the named function in Rust and report the observed result.
    Rust,
}

/// Everything the orchestrating CLI hands to the server.
#[derive(Clone, Debug)]
pub struct ServerConfig {
    /// Manifest path, re-read on every graph and invoke request.
    pub manifest_path: PathBuf,
    /// Socket address the HTTP listener binds to.
    pub bind: SocketAddr,
    /// Invocation strategy used by `/api/invoke`.
    pub invoke_mode: InvokeMode,
}

/// Handler state shared by all routes; cheaply cloned behind an `Arc`.
pub(crate) struct AppState {
    /// Scope registry plus its validated-manifest cache.
    registry: Arc<workspace::ScopeRegistry>,
    /// Address the listener was configured with, used by the Host/Origin guard.
    bind: SocketAddr,
    /// Caps how many live language processes one server may run concurrently.
    runner_slots: Arc<tokio::sync::Semaphore>,
    /// Effective AI provider settings and the backend built from them.
    ai: RwLock<AiRuntime>,
    /// Local `ai.json` path shared with the CLI.
    ai_config_path: PathBuf,
    /// Detached PTY sessions shared by the browser and desktop shells.
    terminal: Arc<terminal::SessionRegistry>,
    /// Live agent turns, so a stop or a project delete can cancel them.
    runs: Arc<agent::runs::AgentRuns>,
    /// Server-owned assistant turn controller: one active turn per conversation.
    turns: Arc<agent::turns::TurnController>,
    /// Runtime-composed UI transport; `None` uses the default loopback SSE bridge.
    ui_bridge: RwLock<Option<Arc<dyn agent::ui_bridge::UiBridgeTransport>>>,
    /// Optional OpenCode sidecar runtime selected by `FNSCOPE_AGENT_RUNTIME=opencode`.
    opencode: Arc<agent::opencode::OpencodeManager>,
    /// Agent engine kernel: built-in, OpenCode and external adapters.
    engines: Arc<agent::engine::EngineRegistry>,
    /// Single-flight rescan coordinator shared by every graph-changing trigger.
    rescan: Arc<rescan::RescanCoordinator>,
    /// Human presence clock and pending auto-continue countdowns per project.
    watcher_presence: Arc<watchers::WatcherPresence>,
    /// Server-owned session runtime: durable pending inbox and single-flight pumps.
    sessions: Arc<session::SessionRuntime>,
    /// Per-project serialization for detached post-seal watcher wake cycles.
    watcher_wakes: std::sync::Mutex<std::collections::HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

/// Runtime AI state; saving settings replaces it without restarting the server.
struct AiRuntime {
    /// Effective values shown in the setup panel.
    settings: ai_settings::AiSettings,
    /// Model backend, absent when no key or local endpoint is configured.
    backend: Option<Arc<dyn assistant::AssistantBackend>>,
    /// A malformed saved file; the panel can still be opened and reset.
    error: Option<String>,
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
            watcher_presence: Arc::new(watchers::WatcherPresence::new()),
            sessions: Arc::new(session::SessionRuntime::new()),
            watcher_wakes: std::sync::Mutex::new(std::collections::HashMap::new()),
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
fn load_ai_runtime(path: &Path) -> AiRuntime {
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

/// Builds the complete route table with state attached, so tests need no socket.
pub fn router(config: ServerConfig) -> Router {
    let workspace =
        workspace::WorkspaceConfig::single(config.manifest_path, config.bind, config.invoke_mode);
    workspace::workspace_router(workspace)
}

/// Builds the shared route table for a workspace-backed state.
pub(crate) fn build_router(state: Arc<AppState>) -> Router {
    session::resume_pending_inboxes(&state);
    Router::new()
        .route("/", get(index))
        .route("/theme.js", get(theme_js))
        .route("/app.js", get(app_js))
        .route("/app.css", get(app_css))
        .route("/api/health", get(health))
        .route("/api/agent/engines", get(agent_engines))
        .route("/api/agent/catalog", get(agent_catalog))
        .route("/api/agent/ab", post(agent_ab))
        .route(
            "/api/agent/engines/opencode/install",
            post(agent_engine_install),
        )
        .route("/api/workspace/refresh", post(refresh_workspace))
        .route("/api/workspace/open", post(open_workspace))
        .route("/api/workspace/create", post(create_workspace))
        .route("/api/workspace/blueprint", get(workspace_blueprint))
        .route("/api/env/probe", get(env_probe_handler))
        .route("/api/scopes", get(scopes))
        .route("/api/tools", get(tool_manifest))
        .route("/api/scopes/{id}", delete(remove_scope))
        .route("/api/scopes/{id}/fn-graph.json", get(scoped_fn_graph))
        .route("/api/scopes/{id}/blueprint", get(scoped_blueprint))
        .route(
            "/api/scopes/{id}/blueprint/check",
            post(scoped_blueprint_check),
        )
        .route(
            "/api/scopes/{id}/blueprint/inspect",
            post(scoped_blueprint_inspect),
        )
        .route(
            "/api/scopes/{id}/blueprint/inspect/fix",
            post(scoped_blueprint_inspect_fix),
        )
        .route(
            "/api/scopes/{id}/blueprint/inspect/annotations",
            post(scoped_blueprint_inspect_annotations),
        )
        .route("/api/scopes/{id}/generate", post(scoped_generate))
        .route(
            "/api/scopes/{id}/schemas",
            get(scoped_schemas).post(create_scoped_schema),
        )
        .route(
            "/api/scopes/{id}/schemas/{schema_id}",
            put(update_scoped_schema).delete(delete_scoped_schema),
        )
        .route("/api/scopes/{id}/schema-links", get(scoped_schema_links))
        .route(
            "/api/scopes/{id}/goals",
            get(goals::list_goals).post(goals::create_goal),
        )
        .route(
            "/api/scopes/{id}/goals/{goal_id}",
            get(goals::goal_detail)
                .put(goals::update_goal)
                .delete(goals::delete_goal),
        )
        .route(
            "/api/scopes/{id}/goals/{goal_id}/revisions/{revision}/approve",
            post(goals::approve_goal),
        )
        .route(
            "/api/scopes/{id}/goals/{goal_id}/revisions/{revision}/reject",
            post(goals::reject_goal),
        )
        .route(
            "/api/scopes/{id}/skills",
            get(goals::list_skills).post(goals::create_skill),
        )
        .route(
            "/api/scopes/{id}/skills/{skill_id}",
            put(goals::update_skill).delete(goals::delete_skill),
        )
        .route(
            "/api/scopes/{id}/plans",
            get(goals::list_plans).post(goals::save_plan),
        )
        .route(
            "/api/scopes/{id}/plans/{plan_id}",
            get(goals::plan_detail).delete(goals::delete_plan),
        )
        .route(
            "/api/scopes/{id}/goal-state",
            get(goals::get_goal_state).put(goals::put_goal_state),
        )
        .route(
            "/api/scopes/{id}/types",
            get(types::list_types).post(types::create_type),
        )
        .route(
            "/api/scopes/{id}/types/{type_id}",
            get(types::type_detail)
                .put(types::update_type)
                .delete(types::delete_type),
        )
        .route(
            "/api/scopes/{id}/annotations",
            get(annotations::list_annotations).post(annotations::create_annotation),
        )
        .route(
            "/api/scopes/{id}/annotations/{annotation_id}",
            get(annotations::annotation_detail).put(annotations::update_annotation),
        )
        .route(
            "/api/scopes/{id}/annotations/{annotation_id}/reply",
            post(annotations::reply_annotation),
        )
        .route(
            "/api/scopes/{id}/annotations/{annotation_id}/resolve",
            post(annotations::resolve_annotation),
        )
        .route(
            "/api/scopes/{id}/annotations/{annotation_id}/dismiss",
            post(annotations::dismiss_annotation),
        )
        .route(
            "/api/scopes/{id}/annotations/{annotation_id}/in-progress",
            post(annotations::in_progress_annotation),
        )
        .route(
            "/api/scopes/{id}/annotations/{annotation_id}/reopen",
            post(annotations::reopen_annotation),
        )
        .route(
            "/api/scopes/{id}/change-blueprints",
            get(changes::list_change_blueprints).post(changes::create_change_blueprint),
        )
        .route(
            "/api/scopes/{id}/change-blueprints/{change_id}",
            get(changes::change_blueprint_detail),
        )
        .route(
            "/api/scopes/{id}/change-blueprints/{change_id}/apply",
            post(changes::apply_change_blueprint),
        )
        .route(
            "/api/scopes/{id}/change-blueprints/{change_id}/promote",
            post(changes::promote_change_blueprint),
        )
        .route(
            "/api/scopes/{id}/change-blueprints/{change_id}/reject",
            post(changes::reject_change_blueprint),
        )
        .route("/api/scopes/{id}/breadcrumbs", get(scoped_breadcrumbs))
        .route("/api/scopes/{id}/file", get(scoped_file))
        .route(
            "/api/scopes/{id}/drafts",
            get(scoped_drafts).post(create_scoped_draft),
        )
        .route(
            "/api/scopes/{id}/drafts/{fn_id}",
            put(update_scoped_draft).delete(delete_scoped_draft),
        )
        .route("/api/scopes/{id}/invoke", post(scoped_invoke))
        .route("/api/scopes/{id}/invoke/stream", post(scoped_invoke_stream))
        .route("/api/scopes/{id}/assistant", post(scoped_assistant))
        .route(
            "/api/scopes/{id}/assistant/activity",
            post(scoped_assistant_activity),
        )
        .route(
            "/api/scopes/{id}/assistant/inbox",
            get(session::scoped_assistant_inbox_list).post(session::scoped_assistant_inbox),
        )
        .route(
            "/api/scopes/{id}/assistant/inbox/{item_id}/steer",
            post(session::scoped_assistant_inbox_steer),
        )
        .route(
            "/api/scopes/{id}/assistant/inbox/{item_id}/queue",
            post(session::scoped_assistant_inbox_queue),
        )
        .route(
            "/api/scopes/{id}/assistant/inbox/{item_id}/cancel",
            post(session::scoped_assistant_inbox_cancel),
        )
        .route(
            "/api/scopes/{id}/assistant/cancel",
            post(session::cancel_scoped_assistant),
        )
        .route(
            "/api/scopes/{id}/assistant/status",
            get(session::scoped_assistant_status),
        )
        .route(
            "/api/scopes/{id}/turns/{turn_id}/cancel",
            post(session::cancel_scoped_turn),
        )
        .route(
            "/api/scopes/{id}/assistant/session",
            get(scoped_assistant_session),
        )
        .route(
            "/api/scopes/{id}/assistant/session/settings",
            post(scoped_assistant_session_settings),
        )
        .route(
            "/api/scopes/{id}/assistant/scopes/{scope_id}/events",
            get(scoped_agent_scope_events),
        )
        .route(
            "/api/scopes/{id}/assistant/scopes/{scope_id}/trace",
            get(scoped_agent_scope_trace),
        )
        .route(
            "/api/scopes/{id}/assistant/engine",
            get(scoped_assistant_engine),
        )
        .route(
            "/api/scopes/{id}/assistant/scopes/{scope_id}/permissions/{call_id}",
            post(scoped_agent_permission_reply),
        )
        .route(
            "/api/scopes/{id}/assistant/ui-ack/{command_id}",
            post(scoped_ui_ack),
        )
        .route(
            "/api/scopes/{id}/assistant/stream",
            get(scoped_agent_stream),
        )
        .route("/api/scopes/{id}/events", get(scoped_graph_events))
        .route("/api/scopes/{id}/sessions", get(scoped_agent_sessions))
        .route(
            "/api/scopes/{id}/sessions/{session_id}/events",
            get(scoped_agent_session_events),
        )
        .route("/api/scopes/{id}/changes", get(scoped_project_changes))
        .route(
            "/api/scopes/{id}/changes/review",
            post(scoped_review_changes),
        )
        .route(
            "/api/watchers",
            get(watcher_profiles).post(watcher_profile_create),
        )
        .route(
            "/api/watchers/{id}",
            put(watcher_profile_update).delete(watcher_profile_delete),
        )
        .route("/api/scopes/{id}/watchers", get(scoped_watchers))
        .route(
            "/api/scopes/{id}/watchers/{watcher_id}/enable",
            post(scoped_watcher_enable),
        )
        .route(
            "/api/scopes/{id}/watchers/{watcher_id}/run",
            post(scoped_watcher_run),
        )
        .route(
            "/api/scopes/{id}/watchers/{watcher_id}/reset",
            post(scoped_watcher_reset),
        )
        .route(
            "/api/scopes/{id}/watchers/{watcher_id}/countdown",
            post(scoped_watcher_countdown),
        )
        .route(
            "/api/scopes/{id}/watchers/{watcher_id}/session",
            get(scoped_watcher_session),
        )
        .route(
            "/api/scopes/{id}/watchers/{watcher_id}/chat",
            post(scoped_watcher_chat),
        )
        .route("/api/scopes/{id}/findings", get(scoped_findings))
        .route("/api/scopes/{id}/agent/tools", get(scoped_agent_tools))
        .route(
            "/api/scopes/{id}/agent/tools/call",
            post(scoped_agent_tool_call),
        )
        .route(
            "/api/scopes/{id}/agent/mcp",
            post(scoped_agent_mcp)
                .get(scoped_agent_mcp_no_stream)
                .delete(scoped_agent_mcp_no_stream),
        )
        .route("/api/assistant/session", get(assistant_session))
        .route(
            "/api/assistant/session/reset",
            post(assistant_session_reset),
        )
        .route(
            "/api/assistant/session/settings",
            post(assistant_session_settings),
        )
        .route("/api/voice/status", get(voice_status))
        .route("/api/voice/tts", post(voice_tts))
        .route("/api/voice/stt", post(voice_stt))
        .route(
            "/api/terminal/sessions",
            get(terminal_sessions_list).post(terminal_sessions_create),
        )
        .route(
            "/api/terminal/sessions/{id}",
            delete(terminal_session_delete),
        )
        .route(
            "/api/terminal/sessions/{id}/input",
            post(terminal_session_input),
        )
        .route(
            "/api/terminal/sessions/{id}/resize",
            post(terminal_session_resize),
        )
        .route(
            "/api/terminal/sessions/{id}/output",
            get(terminal_session_output),
        )
        .route(
            "/api/terminal/sessions/{id}/stream",
            get(terminal_session_stream),
        )
        .route(
            "/api/ai/settings",
            get(ai_settings_get)
                .put(ai_settings_put)
                .delete(ai_settings_delete),
        )
        .route("/api/ai/test", post(ai_test))
        .route(
            "/api/ai/profiles",
            get(ai_profiles_list).post(ai_profile_create),
        )
        .route("/api/ai/profiles/models", post(ai_profile_models))
        .route(
            "/api/ai/profiles/{id}",
            put(ai_profile_update).delete(ai_profile_delete),
        )
        .route("/api/ai/profiles/{id}/activate", post(ai_profile_activate))
        .route("/api/fn-graph.json", get(fn_graph))
        .route("/api/invoke", post(invoke))
        .route("/api/invoke/stream", post(invoke_stream))
        .route("/api/assistant", post(assistant_compat))
        .layer(DefaultBodyLimit::max(workspace::MAX_INVOKE_BODY_BYTES))
        .layer(middleware::from_fn_with_state(
            Arc::clone(&state),
            security_guard,
        ))
        .with_state(state)
}

/// Rejects foreign `Host`/`Origin` values so a browser cannot be rebound onto this server.
async fn security_guard(
    State(state): State<Arc<AppState>>,
    request: Request,
    next: Next,
) -> Response {
    if let Some(host) = request.headers().get(header::HOST) {
        let host = host.to_str().unwrap_or("");
        if !authority_allowed(host, state.bind) {
            return error_response(
                StatusCode::BAD_REQUEST,
                "host must name the local machine".to_owned(),
            );
        }
    }

    if let Some(origin) = request.headers().get(header::ORIGIN) {
        let origin = origin.to_str().unwrap_or("");
        if !origin_allowed(origin, state.bind) {
            return error_response(
                StatusCode::FORBIDDEN,
                "cross-origin requests are not allowed".to_owned(),
            );
        }
    }

    if let Some(site) = request.headers().get("sec-fetch-site") {
        if site.to_str().unwrap_or("") == "cross-site" {
            return error_response(
                StatusCode::FORBIDDEN,
                "cross-site requests are not allowed".to_owned(),
            );
        }
    }

    next.run(request).await
}

/// Reports whether a `Host`/authority names this machine.
fn authority_allowed(authority: &str, bind: SocketAddr) -> bool {
    let host = authority_host(authority);
    if is_loopback_host(host) {
        return true;
    }
    match host.parse::<IpAddr>() {
        Ok(ip) => bind.ip().is_unspecified() || ip == bind.ip(),
        Err(_) => false,
    }
}

/// Extracts the host part of `host:port` or `[ipv6]:port`.
fn authority_host(authority: &str) -> &str {
    let authority = authority.trim();
    if let Some(rest) = authority.strip_prefix('[') {
        return rest.split(']').next().unwrap_or(authority);
    }
    match authority.rsplit_once(':') {
        Some((host, port))
            if !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            host
        }
        _ => authority,
    }
}

/// Reports whether a host string is a loopback name or address.
fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false)
}

/// Reports whether an `Origin` header points back at this local server.
fn origin_allowed(origin: &str, bind: SocketAddr) -> bool {
    let rest = origin
        .trim()
        .strip_prefix("http://")
        .or_else(|| origin.trim().strip_prefix("https://"));
    match rest {
        Some(rest) => {
            let authority = rest.split('/').next().unwrap_or("");
            authority_allowed(authority, bind)
        }
        None => false,
    }
}

/// Serves the single-page application shell with a strict, local-only policy.
async fn index() -> Response {
    asset(INDEX_HTML, "text/html")
}

/// Serves the embedded JavaScript bundle as JavaScript.
async fn app_js() -> Response {
    asset(APP_JS, "text/javascript")
}

/// Serves the pre-paint palette bootstrap as JavaScript.
async fn theme_js() -> Response {
    asset(THEME_JS, "text/javascript")
}

/// Serves the embedded stylesheet as CSS.
async fn app_css() -> Response {
    asset(APP_CSS, "text/css")
}

/// Wraps a static asset with its narrow content type and the embedded-asset CSP.
///
/// Browsers and WebView2 can keep an old bundle for a long-lived tab, so every
/// embedded asset is explicitly uncacheable instead of relying on heuristics.
fn asset(body: &'static str, content_type: &'static str) -> Response {
    (
        StatusCode::OK,
        [
            ("content-type", content_type),
            ("content-security-policy", CONTENT_SECURITY_POLICY),
            ("cache-control", "no-store, no-cache, must-revalidate"),
            ("pragma", "no-cache"),
        ],
        body,
    )
        .into_response()
}

/// Fingerprint of the embedded UI build, read from the served index.html.
///
/// `ui/build.sh` stamps the copy with the same hash `scripts/check-surfaces.sh`
/// compares, so `/api/health` can prove which UI a server is carrying.
pub fn ui_build_hash() -> String {
    const MARKER: &str = "name=\"fnscope-build\" content=\"";
    let Some(start) = INDEX_HTML.find(MARKER) else {
        return "unknown".to_owned();
    };
    let rest = &INDEX_HTML[start + MARKER.len()..];
    let Some(end) = rest.find('"') else {
        return "unknown".to_owned();
    };
    rest[..end].to_owned()
}

/// One server-driven tool manifest for the frontend chip validator.
///
/// It is built from the same catalog the agent advertises, so argument names and
/// enum values cannot drift between the model and the UI.
async fn tool_manifest() -> Json<Value> {
    let policy = fnscope_agent::Policy::build();
    let tools: Vec<Value> = crate::agent::catalog::tools_for_mode("build")
        .into_iter()
        .map(|spec| {
            let frontend = crate::agent::tools::app::FRONTEND_TOOLS.contains(&spec.name.as_str())
                || spec.name.starts_with("app.")
                || spec.name.starts_with("ui.");
            let permission = match policy.evaluate(&spec.name, "*") {
                fnscope_agent::Effect::Allow => "allow",
                fnscope_agent::Effect::Ask => "ask",
                fnscope_agent::Effect::Deny => "deny",
            };
            json!({
                "name": spec.name,
                "description": spec.description,
                "schema": &spec.parameters,
                "parameters": &spec.parameters,
                "origin": if frontend { "frontend" } else { "backend" },
                "permission": permission,
            })
        })
        .collect();
    Json(json!({ "tools": tools }))
}

/// Reports liveness plus whether an assistant runtime can answer a turn.
async fn health(State(state): State<Arc<AppState>>) -> Json<Value> {
    let backend_configured = state
        .ai
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .backend
        .is_some();
    let opencode = state.opencode.status();
    let engines = state.engines.list();
    let configured = backend_configured || engines.active != "builtin";
    Json(json!({
        "ok": true,
        "tool": "fnscope",
        "version": env!("CARGO_PKG_VERSION"),
        "ui_hash": ui_build_hash(),
        "assistant": {
            "configured": configured,
            "agentRuntime": engines.active,
            "opencodeAvailable": opencode.available,
        },
    }))
}

/// Lists installed agent engines and the active selection.
async fn agent_engines(
    State(state): State<Arc<AppState>>,
) -> Json<agent::engine::EngineListResponse> {
    state.engines.refresh_manifests();
    Json(state.engines.list())
}

/// GET /api/agent/catalog - curated agent catalog, provider models and thinking variants.
async fn agent_catalog(
    State(state): State<Arc<AppState>>,
) -> Json<agent::curated::AgentCatalogResponse> {
    state.engines.refresh_manifests();
    let settings = snapshot_settings(&state);
    let api_key = settings.request_key();
    let fallback_model = settings.model.clone();
    let fetch_base = if settings.configured() {
        settings.base_url.clone()
    } else {
        String::new()
    };
    let provider_catalog = state.opencode.provider_catalog();
    let fallback_for_error = fallback_model.clone();
    let fallback_source = settings.model_source.clone();
    let manager = Arc::clone(&state.opencode);
    let mut models = tokio::task::spawn_blocking(move || {
        let cli_models = manager.catalog_models();
        agent::curated::model_options(
            &fetch_base,
            api_key.as_deref(),
            &fallback_model,
            provider_catalog.as_ref(),
            &cli_models,
            &fallback_source,
        )
    })
    .await
    .unwrap_or_else(|_| {
        vec![agent::curated::ModelOption {
            id: fallback_for_error.clone(),
            label: fallback_for_error.clone(),
            provider: "Provider".to_owned(),
            source: "provider".to_owned(),
            free: false,
            vision: crate::ai_settings::is_vision_model(&fallback_for_error),
            thinking: Vec::new(),
        }]
    });
    // Include saved models from the active profile so offline/custom endpoints
    // remain selectable inside the picker.
    if let Some(active) = settings
        .profiles
        .iter()
        .find(|profile| profile.id == settings.active_profile_id)
    {
        for saved_model in &active.models {
            let trimmed = saved_model.trim();
            if trimmed.is_empty() || models.iter().any(|entry| entry.id == trimmed) {
                continue;
            }
            models.push(agent::curated::ModelOption {
                id: trimmed.to_owned(),
                label: trimmed.to_owned(),
                provider: active.name.clone(),
                source: "provider".to_owned(),
                free: false,
                vision: crate::ai_settings::is_vision_model(trimmed),
                thinking: Vec::new(),
            });
        }
    }
    Json(agent::curated::response(&state.engines, &settings, models))
}

/// Clones the effective AI settings for catalog assembly without holding the lock.
fn snapshot_settings(state: &AppState) -> ai_settings::AiSettings {
    let ai = state
        .ai
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    ai.settings.clone()
}

/// Request body for the automatic MCP-vs-CLI A/B runner.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AgentAbRequest {
    /// External engine adapter id; defaults to the active engine.
    #[serde(default)]
    engine_id: Option<String>,
    /// Prompt sent to both arms.
    question: String,
    /// Rendered project context sent to both arms.
    #[serde(default)]
    context: String,
    /// `plan` or `build`; defaults to `build`.
    #[serde(default)]
    mode: Option<String>,
    /// `full` or `limited`; defaults to `full`.
    #[serde(default)]
    access: Option<String>,
    /// Optional fixture directory copied into each arm's isolated root.
    #[serde(default)]
    fixture_root: Option<String>,
}

/// POST /api/agent/ab - run the same prompt through MCP and CLI external-engine arms.
async fn agent_ab(
    State(state): State<Arc<AppState>>,
    Json(request): Json<AgentAbRequest>,
) -> Response {
    let question = match assistant::normalize_question(&request.question) {
        Ok(question) => question,
        Err(message) => return assistant_error(StatusCode::BAD_REQUEST, message),
    };
    let engine_id = request
        .engine_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| state.engines.active_id());
    if engine_id == "builtin" || engine_id == "opencode" {
        return assistant_error(
            StatusCode::BAD_REQUEST,
            "A/B runner compares external engine adapters; configure an external engines/*.json manifest"
                .to_owned(),
        );
    }
    let mode = match request.mode.as_deref().map(str::trim).unwrap_or("") {
        "" | "build" => "build",
        "plan" => "plan",
        other => {
            return assistant_error(
                StatusCode::BAD_REQUEST,
                format!("unknown agent mode: {other}"),
            )
        }
    };
    let access = match request.access.as_deref().map(str::trim).unwrap_or("") {
        "" | "full" => "full",
        "limited" => "limited",
        other => {
            return assistant_error(
                StatusCode::BAD_REQUEST,
                format!("unknown access level: {other}"),
            )
        }
    };
    let fixture_root = request
        .fixture_root
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    if let Some(path) = fixture_root.as_ref() {
        if !path.is_dir() {
            return assistant_error(
                StatusCode::BAD_REQUEST,
                format!("fixtureRoot is not a directory: {}", path.display()),
            );
        }
    }
    let ab_request = agent::ab::AbRequest {
        engine_id,
        question,
        context: request.context,
        mode: mode.to_owned(),
        access: access.to_owned(),
        mcp_base_url: format!("http://127.0.0.1:{}", state.bind.port()),
        fixture_root,
    };
    let registry = Arc::clone(&state.engines);
    let ran = tokio::task::spawn_blocking(move || agent::ab::run_ab(&registry, &ab_request)).await;
    match ran {
        Ok(Ok(report)) => Json(report).into_response(),
        Ok(Err(error)) => {
            assistant_error(StatusCode::BAD_REQUEST, format!("A/B run failed: {error}"))
        }
        Err(error) => assistant_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("A/B task failed: {error}"),
        ),
    }
}

/// Optional body for the one-click engine installer.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct AgentEngineInstallRequest {
    /// Engine id to install; currently only `opencode`.
    #[serde(default)]
    engine: Option<String>,
}

/// POST /api/agent/engines/opencode/install - provision the pinned OpenCode binary.
async fn agent_engine_install(
    State(state): State<Arc<AppState>>,
    Json(request): Json<AgentEngineInstallRequest>,
) -> Response {
    if let Some(engine) = request
        .engine
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if engine != "opencode" {
            return error_response(
                StatusCode::NOT_FOUND,
                format!("unknown installable engine: {engine}"),
            );
        }
    }
    let engines_dir = state.engines.engines_dir().to_path_buf();
    let installed =
        tokio::task::spawn_blocking(move || agent::opencode::install_opencode(&engines_dir)).await;
    match installed {
        Ok(Ok(path)) => {
            state.opencode.register_binary(path);
            state.engines.refresh_manifests();
            Json(state.engines.list()).into_response()
        }
        Ok(Err(error)) => error_response(
            StatusCode::BAD_GATEWAY,
            format!("could not install OpenCode: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("OpenCode install task failed: {error}"),
        ),
    }
}

/// GET /api/scopes/{id}/assistant/engine - active engine + mapped external session ids.
async fn scoped_assistant_engine(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return unknown_scope(&id);
    };
    let list = state.engines.list();
    let active = list.active;
    let descriptor = list
        .engines
        .iter()
        .find(|engine| engine.id == active)
        .cloned();
    let key = session_scope_key(&scope);
    let active_for_task = active.clone();
    let snapshot = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        let Some(session) = store.get_assistant_session(&key)? else {
            return Ok(json!({
                "assistantSessionId": null,
                "engineId": active_for_task,
                "engine": descriptor,
                "session": null,
                "sessions": [],
            }));
        };
        let bindings = store.list_engine_sessions(&session.id)?;
        let sessions: Vec<Value> = bindings
            .iter()
            .map(|binding| {
                json!({
                    "engineId": binding.engine_id,
                    "externalSessionId": binding.external_session_id,
                    "directory": binding.directory,
                    "updatedAt": binding.updated_at,
                })
            })
            .collect();
        let active_binding = bindings
            .iter()
            .find(|binding| binding.engine_id == active_for_task)
            .map(|binding| {
                json!({
                    "engineId": binding.engine_id,
                    "externalSessionId": binding.external_session_id,
                    "directory": binding.directory,
                    "updatedAt": binding.updated_at,
                })
            });
        Ok(json!({
            "assistantSessionId": session.id,
            "engineId": active_for_task,
            "engine": descriptor,
            "session": active_binding,
            "sessions": sessions,
        }))
    })
    .await;
    match snapshot {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not load engine session: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("engine session task failed: {error}"),
        ),
    }
}

/// Lists every configured scope with its availability and relative root.
async fn scopes(State(state): State<Arc<AppState>>) -> Json<workspace::ScopeList> {
    let configured = state.registry.scopes();
    let mut descriptors = Vec::with_capacity(configured.len());
    for scope in &configured {
        // A browser removal deletes the store row; hide the stale scope until restart.
        if scope
            .project_root
            .as_deref()
            .is_some_and(|root| !state.registry.project_exists(root))
        {
            continue;
        }
        descriptors.push(state.registry.descriptor(scope).await);
    }
    let default_scope = state.registry.default_scope();
    let default_scope = if descriptors.iter().any(|scope| scope.id == default_scope) {
        default_scope
    } else {
        descriptors
            .first()
            .map(|scope| scope.id.clone())
            .unwrap_or_else(|| state.registry.default_scope())
    };
    Json(workspace::ScopeList {
        scopes: descriptors,
        default_scope,
    })
}

/// Rebuilds the scope registry from the store after an out-of-process scan.
async fn refresh_workspace(State(state): State<Arc<AppState>>) -> Response {
    // P4: refresh is a real rescan. Manifest-only boot reloads use the registry
    // directly; the HTTP route must pick up edits made on disk.
    let coordinator = Arc::clone(&state.rescan);
    let refresh = tokio::task::spawn_blocking(move || coordinator.rescan_all("manual")).await;
    match refresh {
        Ok(Ok(count)) => {
            Json(json!({ "ok": true, "scopes": count, "rescanned": true })).into_response()
        }
        Ok(Err(message)) => error_response(StatusCode::INTERNAL_SERVER_ERROR, message),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("refresh task failed: {error}"),
        ),
    }
}

/// Request body for opening a local folder in the workspace.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpenWorkspaceRequest {
    /// Absolute folder (or file whose parent folder is scanned).
    path: String,
}

/// Scans a chosen folder into the store, then makes it the newest registered scope.
async fn open_workspace(
    State(state): State<Arc<AppState>>,
    Json(request): Json<OpenWorkspaceRequest>,
) -> Response {
    let requested = request.path.trim().to_owned();
    if requested.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "path is required".to_owned());
    }
    let target = match PathBuf::from(&requested).canonicalize() {
        Ok(path) if path.is_dir() => path,
        Ok(path) if path.is_file() => match path.parent() {
            Some(parent) => parent.to_path_buf(),
            None => {
                return error_response(
                    StatusCode::BAD_REQUEST,
                    "the file has no parent folder".to_owned(),
                )
            }
        },
        Ok(_) => {
            return error_response(
                StatusCode::BAD_REQUEST,
                "path is not a file or folder".to_owned(),
            )
        }
        Err(error) => {
            return error_response(
                StatusCode::BAD_REQUEST,
                format!("cannot resolve {requested}: {error}"),
            )
        }
    };
    let Some(store) = state.registry.store() else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    let scan_target = target.clone();
    let relink_store = Arc::clone(&store);
    let scanned = tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
        let options = fnscope_core::ScanOptions {
            target_dir: scan_target.clone(),
            ..Default::default()
        };
        let (graph, report) =
            fnscope_core::scan(&options, Path::new("."), chrono::Utc::now().to_rfc3339())?;
        let display_root = scan_target
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .unwrap_or(".")
            .to_owned();
        store.upsert_graph_from(&scan_target, &display_root, "", "", &graph, "manual")?;
        store.upsert_scanned_schemas(&scan_target, &report.schemas, &report.schema_links)?;
        Ok(())
    })
    .await;
    match scanned {
        Ok(Ok(())) => {}
        Ok(Err(error)) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("scan failed: {error}"),
            )
        }
        Err(error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("scan task failed: {error}"),
            )
        }
    }
    if let Err(message) = state.registry.refresh_from_store() {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, message);
    }
    let roots: Vec<symbols::RootScope> = state
        .registry
        .scopes()
        .into_iter()
        .filter_map(|scope| {
            scope
                .project_root
                .map(|root| (scope.id, PathBuf::from(root)))
        })
        .collect();
    match tokio::task::spawn_blocking(move || symbols::relink_roots(&roots, &relink_store)).await {
        Ok(Ok(_)) => {}
        Ok(Err(error)) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("breadcrumb linking failed: {error}"),
            )
        }
        Err(error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("breadcrumb task failed: {error}"),
            )
        }
    }
    let scope_id = fnscope_store::canonical_root(&target)
        .ok()
        .and_then(|root| {
            state
                .registry
                .scopes()
                .into_iter()
                .find(|scope| scope.project_root.as_deref() == Some(root.as_str()))
                .map(|scope| scope.id)
        });
    // The scan above was out-of-band, so seed the coordinator's baseline.
    if let Some(scope_id) = scope_id.as_deref() {
        let _ = state.rescan.note_scan(scope_id);
    }
    Json(json!({ "ok": true, "scopeId": scope_id })).into_response()
}

/// Request body for creating a project with its intended stack before any code exists.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateWorkspaceRequest {
    /// Folder to create: an existing directory or a missing leaf inside an existing parent.
    path: String,
    /// Human-readable project name.
    name: String,
    /// Intended implementation language, freeform and never validated against a list.
    language: String,
    /// Optional framework choice.
    #[serde(default)]
    framework: Option<String>,
    /// Optional database choice.
    #[serde(default)]
    database: Option<String>,
    /// Optional freeform notes.
    #[serde(default)]
    notes: Option<String>,
}

/// Query for resolving a project blueprint from a directory path.
#[derive(serde::Deserialize)]
struct WorkspaceBlueprintQuery {
    /// Directory whose canonical root is looked up in the store.
    path: String,
}

/// Rejects a value that cannot be a single safe directory component.
fn validate_single_component(value: &str, field: &str) -> Result<(), String> {
    if value.is_empty() {
        return Err(format!("{field} must not be empty"));
    }
    if value == "." || value == ".." {
        return Err(format!("{field} must be a single path component"));
    }
    if value.contains('/') || value.contains('\\') || value.contains('\0') {
        return Err(format!("{field} must be a single path component"));
    }
    Ok(())
}

/// Resolves a create target: an existing directory, or a missing leaf inside an existing parent.
fn resolve_create_target(requested: &str) -> Result<PathBuf, String> {
    let path = Path::new(requested);
    if path.exists() {
        let canonical = path
            .canonicalize()
            .map_err(|error| format!("cannot resolve {requested}: {error}"))?;
        if !canonical.is_dir() {
            return Err("path is not a directory".to_owned());
        }
        return Ok(canonical);
    }
    let leaf = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "path must end with a directory name".to_owned())?;
    validate_single_component(leaf, "path")?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let canonical_parent = parent
        .canonicalize()
        .map_err(|error| format!("cannot resolve parent of {requested}: {error}"))?;
    if !canonical_parent.is_dir() {
        return Err("the parent path is not a directory".to_owned());
    }
    Ok(canonical_parent.join(leaf))
}

/// Creates a project and its blueprint, then makes it the newest registered scope.
async fn create_workspace(
    State(state): State<Arc<AppState>>,
    Json(request): Json<CreateWorkspaceRequest>,
) -> Response {
    let blueprint = ProjectBlueprint {
        name: request.name,
        language: request.language,
        framework: request.framework,
        database: request.database,
        notes: request.notes,
    }
    .normalized();

    if let Err(message) = blueprint.validate() {
        return error_response(StatusCode::BAD_REQUEST, message);
    }
    if let Err(message) = validate_single_component(&blueprint.name, "name") {
        return error_response(StatusCode::BAD_REQUEST, message);
    }

    let requested = request.path.trim().to_owned();
    if requested.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "path is required".to_owned());
    }
    let target = match resolve_create_target(&requested) {
        Ok(target) => target,
        Err(message) => return error_response(StatusCode::BAD_REQUEST, message),
    };

    let Some(store) = state.registry.store() else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };

    let blueprint_for_store = blueprint.clone();
    let created =
        tokio::task::spawn_blocking(move || store.create_project(&target, &blueprint_for_store))
            .await;

    let summary = match created {
        Ok(Ok(summary)) => summary,
        Ok(Err(error)) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("could not create project: {error}"),
            )
        }
        Err(error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("create task failed: {error}"),
            )
        }
    };

    if let Err(message) = state.registry.refresh_from_store() {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, message);
    }

    Json(json!({
        "ok": true,
        "scopeId": workspace::scope_id_for_root(&summary.root),
        "project": blueprint,
    }))
    .into_response()
}

/// Reports every probeable runtime so the UI can badge availability without blocking.
async fn env_probe_handler() -> Json<Value> {
    let runtimes = tokio::task::spawn_blocking(env_probe::probe)
        .await
        .unwrap_or_default();
    Json(json!({ "ok": true, "runtimes": runtimes }))
}

/// Serves one store-backed scope's blueprint, or 404 for unknown/manifest-only scopes.
async fn scoped_blueprint(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(root) = scope.project_root.clone() else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    let loaded = tokio::task::spawn_blocking(move || store.blueprint(Path::new(&root))).await;
    match loaded {
        Ok(Ok(Some(blueprint))) => Json(blueprint).into_response(),
        Ok(Ok(None)) => error_response(
            StatusCode::NOT_FOUND,
            "no blueprint saved for this scope".to_owned(),
        ),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not read blueprint: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("blueprint task failed: {error}"),
        ),
    }
}

/// Runs the deterministic gap-check over one scope; read-only, never applies a patch.
async fn scoped_blueprint_check(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let checked = tokio::task::spawn_blocking(move || {
        let snapshot = store.blueprint_snapshot(Path::new(&root))?;
        Ok::<_, anyhow::Error>(fnscope_core::check_blueprint(&snapshot))
    })
    .await;
    match checked {
        Ok(Ok(check)) => Json(check).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not check blueprint: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("blueprint check task failed: {error}"),
        ),
    }
}

/// Reads the selected issue ids from a fix/annotate JSON body; missing is empty.
fn inspect_issue_ids(body: &Value) -> Vec<String> {
    body.get("issueIds")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Runs the internal five-check Blueprint inspection; read-only.
async fn scoped_blueprint_inspect(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let inspected = tokio::task::spawn_blocking(move || {
        blueprint_inspect::inspect_scope(&store, Path::new(&root), &id)
    })
    .await;
    match inspected {
        Ok(Ok(inspection)) => Json(inspection).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not inspect blueprint: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("blueprint inspect task failed: {error}"),
        ),
    }
}

/// Applies selected deterministic repairs by issue id, then returns the fresh inspection.
async fn scoped_blueprint_inspect_fix(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<Value>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let issue_ids = inspect_issue_ids(&body);
    let fixed = tokio::task::spawn_blocking(move || {
        blueprint_inspect::fix_scope(&store, Path::new(&root), &id, &issue_ids)
    })
    .await;
    match fixed {
        Ok(Ok(outcome)) => {
            if let Some(response) = refresh_after_schema_write(&state) {
                return response;
            }
            Json(json!({
                "inspection": outcome.inspection,
                "applied": outcome.applied,
                "skipped": outcome.skipped,
            }))
            .into_response()
        }
        Ok(Err(error)) => error_response(
            StatusCode::BAD_REQUEST,
            format!("could not apply blueprint fixes: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("blueprint fix task failed: {error}"),
        ),
    }
}

/// Creates durable agent-authored annotations for selected review issues.
async fn scoped_blueprint_inspect_annotations(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<Value>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let issue_ids = inspect_issue_ids(&body);
    let annotated = tokio::task::spawn_blocking(move || {
        blueprint_inspect::annotate_scope(&store, Path::new(&root), &id, &issue_ids)
    })
    .await;
    match annotated {
        Ok(Ok(outcome)) => Json(json!({
            "inspection": outcome.inspection,
            "annotations": outcome.annotations,
            "skipped": outcome.skipped,
        }))
        .into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::BAD_REQUEST,
            format!("could not create blueprint annotations: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("blueprint annotation task failed: {error}"),
        ),
    }
}

/// Body for a dry-run or apply generation request; both flags default to false.
#[derive(serde::Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct GenerateRequest {
    /// Build the plan only and leave the disk and graph untouched.
    #[serde(default)]
    dry_run: bool,
    /// Allow replacing a target that lacks the generated marker.
    #[serde(default)]
    overwrite: bool,
}

/// Result of one generation pass, including the "everything blocked" conflict flag.
struct GenerateOutcome {
    /// Plan shared by the dry-run response and the apply response.
    plan: fnscope_model::GeneratePlan,
    /// True when an apply had no writable file because every target is unowned.
    conflict: bool,
}

/// Plans, optionally applies, then re-scans so generated functions enter the graph.
async fn scoped_generate(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<GenerateRequest>, JsonRejection>,
) -> Response {
    let Json(request) = match payload {
        Ok(payload) => payload,
        Err(error) => {
            return error_response(
                StatusCode::BAD_REQUEST,
                format!("invalid generate body: {error}"),
            )
        }
    };
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let root_path = PathBuf::from(&root);
    let dry_run = request.dry_run;
    let overwrite = request.overwrite;
    let outcome = tokio::task::spawn_blocking(move || -> anyhow::Result<GenerateOutcome> {
        let snapshot = store.blueprint_snapshot(&root_path)?;
        let input = fnscope_core::GenerateInput {
            root: &root_path,
            blueprint: snapshot.blueprint.as_ref(),
            schemas: &snapshot.schemas,
            drafts: &snapshot.drafts,
            overwrite,
        };
        let mut plan = fnscope_core::plan_generation(&input)?;
        let all_blocked = !plan.files.is_empty()
            && plan.created == 0
            && plan.updated == 0
            && plan.blocked == plan.files.len();
        if dry_run || all_blocked {
            return Ok(GenerateOutcome {
                conflict: !dry_run && all_blocked,
                plan,
            });
        }
        fnscope_core::apply_generation(&input, &plan)?;
        plan.applied = true;

        // Re-scan with the same canonical root the registry stores so the new
        // functions appear in the existing graph and every UI view.
        let options = fnscope_core::ScanOptions {
            target_dir: root_path.clone(),
            ..Default::default()
        };
        let (graph, report) =
            fnscope_core::scan(&options, Path::new("."), chrono::Utc::now().to_rfc3339())?;
        let display_root = root_path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .unwrap_or(".")
            .to_owned();
        store.upsert_graph(&root_path, &display_root, "", "", &graph)?;
        store.upsert_scanned_schemas(&root_path, &report.schemas, &report.schema_links)?;
        let roots = crate::symbols::roots_from_store(&store)?;
        crate::symbols::relink_roots(&roots, &store)?;
        Ok(GenerateOutcome {
            plan,
            conflict: false,
        })
    })
    .await;
    let outcome = match outcome {
        Ok(Ok(outcome)) => outcome,
        Ok(Err(error)) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("generation failed: {error}"),
            )
        }
        Err(error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("generation task failed: {error}"),
            )
        }
    };
    if outcome.conflict {
        return error_response(
            StatusCode::CONFLICT,
            "every generated file is blocked; pass overwrite=true to replace unowned files"
                .to_owned(),
        );
    }
    if !dry_run {
        if let Err(message) = state.registry.refresh_from_store() {
            return error_response(StatusCode::INTERNAL_SERVER_ERROR, message);
        }
    }
    Json(outcome.plan).into_response()
}

/// Resolves a scope id to its store and canonical project root for schema routes.
fn schema_scope(
    state: &AppState,
    id: &str,
) -> std::result::Result<(Arc<fnscope_store::Store>, String), Response> {
    if !workspace::is_valid_scope_id(id) {
        return Err(unknown_scope(id));
    }
    let Some(scope) = state.registry.scope(id) else {
        return Err(unknown_scope(id));
    };
    let Some(root) = scope.project_root.clone() else {
        return Err(unknown_scope(id));
    };
    let Some(store) = state.registry.store() else {
        return Err(error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        ));
    };
    Ok((store, root))
}

/// Rejects a relation that names neither its own schema nor an existing one.
fn validate_schema_targets(schema: &SchemaRecord, known: &[String]) -> Result<(), String> {
    for relation in &schema.relations {
        if relation.target_schema_id != schema.id && !known.contains(&relation.target_schema_id) {
            return Err(format!(
                "relation {:?} targets unknown schema {:?}",
                relation.id, relation.target_schema_id
            ));
        }
    }
    Ok(())
}

/// Reads every schema id for target validation before a write.
async fn known_schema_ids(
    store: Arc<fnscope_store::Store>,
    root: String,
) -> std::result::Result<Vec<String>, Response> {
    match tokio::task::spawn_blocking(move || store.list_schemas(Path::new(&root))).await {
        Ok(Ok(schemas)) => Ok(schemas.into_iter().map(|schema| schema.id).collect()),
        Ok(Err(error)) => Err(error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not read schemas: {error}"),
        )),
        Err(error) => Err(error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("schema task failed: {error}"),
        )),
    }
}

/// Refreshes the registry after a schema write; a failure becomes a 500 response.
fn refresh_after_schema_write(state: &AppState) -> Option<Response> {
    state
        .registry
        .refresh_from_store()
        .err()
        .map(|message| error_response(StatusCode::INTERNAL_SERVER_ERROR, message))
}

/// Lists the touchpoints inferred by the last scan for one scope.
async fn scoped_schema_links(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let listed = tokio::task::spawn_blocking(move || store.schema_links(Path::new(&root))).await;
    match listed {
        Ok(Ok(links)) => Json(json!({ "links": links })).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not list schema links: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("schema link task failed: {error}"),
        ),
    }
}

/// Query for `GET /api/scopes/{id}/breadcrumbs`.
#[derive(Deserialize)]
struct BreadcrumbQuery {
    symbol: String,
    #[serde(default)]
    file: Option<String>,
}

/// Returns the aggregated cross-scope trace for one symbol.
async fn scoped_breadcrumbs(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<BreadcrumbQuery>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let symbol = query.symbol.trim().to_owned();
    if symbol.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "symbol is required".to_owned());
    }
    let Some(store) = state.registry.store() else {
        return unknown_scope(&id);
    };
    if state.registry.scope(&id).is_none() {
        return unknown_scope(&id);
    }
    let file = query.file.filter(|value| !value.trim().is_empty());
    let loaded =
        tokio::task::spawn_blocking(move || store.symbol_breadcrumbs(&symbol, file.as_deref()))
            .await;
    match loaded {
        Ok(Ok(rows)) => {
            let trace = fnscope_model::SymbolTrace::from_rows(&query.symbol, rows);
            Json(json!({
                "ok": true,
                "symbol": trace.symbol,
                "definitions": trace.definitions,
                "exports": trace.exports,
                "callers": trace.callers,
                "external": trace.external,
                "indirect": trace.indirect,
                "untrusted": trace.untrusted,
            }))
            .into_response()
        }
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not read breadcrumbs: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("breadcrumb task failed: {error}"),
        ),
    }
}

/// Query for `GET /api/scopes/{id}/file`.
#[derive(Deserialize)]
struct FilePeekQuery {
    path: String,
    #[serde(default)]
    line: Option<usize>,
    #[serde(default)]
    root: Option<String>,
}

/// Reads one file from any registered root for the breadcrumb popover.
async fn scoped_file(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<FilePeekQuery>,
) -> Response {
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return unknown_scope(&id);
    };
    let path = query.path.trim().to_owned();
    if path.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "path is required".to_owned());
    }
    let tool = crate::agent::tools::filesystem::ReadFileTool::new(
        query
            .root
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| scope.scan_root.clone()),
    )
    .with_store(store);
    let call = fnscope_agent::ToolCall {
        id: "file-peek".to_owned(),
        name: "workspace.read_file".to_owned(),
        args: json!({ "path": path }),
    };
    let result = fnscope_agent::Tool::execute(&tool, &call);
    if !result.ok {
        return error_response(StatusCode::NOT_FOUND, result.summary);
    }
    Json(json!({
        "ok": true,
        "path": result.data["path"],
        "root": result.data["root"],
        "text": result.data["text"],
        "line": query.line.unwrap_or(1).max(1),
    }))
    .into_response()
}

/// Lists every schema in one store-backed scope.
async fn scoped_schemas(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let listed = tokio::task::spawn_blocking(move || store.list_schemas(Path::new(&root))).await;
    match listed {
        Ok(Ok(schemas)) => Json(json!({ "ok": true, "schemas": schemas })).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not list schemas: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("schema task failed: {error}"),
        ),
    }
}

/// Creates one schema, assigning missing ids and rejecting an unknown target.
async fn create_scoped_schema(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(mut schema): Json<SchemaRecord>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    schema = schema.normalized();
    schema.ensure_ids();
    if let Err(message) = schema.validate() {
        return error_response(StatusCode::BAD_REQUEST, message);
    }
    let known = match known_schema_ids(Arc::clone(&store), root.clone()).await {
        Ok(known) => known,
        Err(response) => return response,
    };
    if let Err(message) = validate_schema_targets(&schema, &known) {
        return error_response(StatusCode::BAD_REQUEST, message);
    }
    let write = schema;
    let created =
        tokio::task::spawn_blocking(move || store.create_schema(Path::new(&root), &write)).await;
    match created {
        Ok(Ok(CreateSchemaOutcome::Created(schema))) => {
            if let Some(response) = refresh_after_schema_write(&state) {
                return response;
            }
            Json(json!({ "ok": true, "schema": schema })).into_response()
        }
        Ok(Ok(CreateSchemaOutcome::Duplicate)) => {
            error_response(StatusCode::CONFLICT, "schema id already exists".to_owned())
        }
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not create schema: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("schema task failed: {error}"),
        ),
    }
}

/// Replaces one schema's fields and relations while keeping its id and position.
async fn update_scoped_schema(
    State(state): State<Arc<AppState>>,
    AxumPath((id, schema_id)): AxumPath<(String, String)>,
    Json(mut schema): Json<SchemaRecord>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !schema.id.trim().is_empty() && schema.id.trim() != schema_id {
        return error_response(
            StatusCode::BAD_REQUEST,
            "schema id in the body must match the path".to_owned(),
        );
    }
    schema.id = schema_id.clone();
    schema = schema.normalized();
    schema.ensure_ids();
    if let Err(message) = schema.validate() {
        return error_response(StatusCode::BAD_REQUEST, message);
    }

    let lookup_store = Arc::clone(&store);
    let lookup_root = root.clone();
    let lookup_id = schema_id.clone();
    let existing =
        tokio::task::spawn_blocking(move || store.get_schema(Path::new(&lookup_root), &lookup_id))
            .await;
    match existing {
        Ok(Ok(Some(_))) => {}
        Ok(Ok(None)) => {
            return error_response(StatusCode::NOT_FOUND, "schema not found".to_owned())
        }
        Ok(Err(error)) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("could not read schema: {error}"),
            )
        }
        Err(error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("schema task failed: {error}"),
            )
        }
    }

    let known = match known_schema_ids(Arc::clone(&lookup_store), root.clone()).await {
        Ok(known) => known,
        Err(response) => return response,
    };
    if let Err(message) = validate_schema_targets(&schema, &known) {
        return error_response(StatusCode::BAD_REQUEST, message);
    }
    let write = schema;
    let updated =
        tokio::task::spawn_blocking(move || lookup_store.upsert_schema(Path::new(&root), &write))
            .await;
    match updated {
        Ok(Ok(schema)) => {
            if let Some(response) = refresh_after_schema_write(&state) {
                return response;
            }
            Json(json!({ "ok": true, "schema": schema })).into_response()
        }
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not update schema: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("schema task failed: {error}"),
        ),
    }
}

/// Deletes one schema unless another schema still points at it.
async fn delete_scoped_schema(
    State(state): State<Arc<AppState>>,
    AxumPath((id, schema_id)): AxumPath<(String, String)>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let removed =
        tokio::task::spawn_blocking(move || store.delete_schema(Path::new(&root), &schema_id))
            .await;
    match removed {
        Ok(Ok(DeleteSchemaOutcome::Deleted(schema))) => {
            if let Some(response) = refresh_after_schema_write(&state) {
                return response;
            }
            Json(json!({ "ok": true, "deleted": schema.id })).into_response()
        }
        Ok(Ok(DeleteSchemaOutcome::NotFound)) => {
            error_response(StatusCode::NOT_FOUND, "schema not found".to_owned())
        }
        Ok(Ok(DeleteSchemaOutcome::Referenced { schemas, drafts })) => {
            let referrers: Vec<Value> = schemas
                .into_iter()
                .map(|referrer| {
                    json!({
                        "schemaId": referrer.schema_id,
                        "name": referrer.name,
                        "relationIds": referrer.relation_ids,
                    })
                })
                .collect();
            let draft_referrers: Vec<Value> = drafts
                .into_iter()
                .map(|referrer| {
                    json!({
                        "fnId": referrer.fn_id,
                        "name": referrer.name,
                        "edgeIds": referrer.edge_ids,
                    })
                })
                .collect();
            (
                StatusCode::CONFLICT,
                Json(json!({
                    "error": "schema is still referenced",
                    "referrers": referrers,
                    "draftReferrers": draft_referrers,
                })),
            )
                .into_response()
        }
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not delete schema: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("schema task failed: {error}"),
        ),
    }
}

/// Reads every draft id for edge target validation before a write.
async fn known_draft_ids(
    store: Arc<fnscope_store::Store>,
    root: String,
) -> std::result::Result<Vec<String>, Response> {
    match tokio::task::spawn_blocking(move || store.list_drafts(Path::new(&root))).await {
        Ok(Ok(drafts)) => Ok(drafts.into_iter().map(|draft| draft.id).collect()),
        Ok(Err(error)) => Err(error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not read drafts: {error}"),
        )),
        Err(error) => Err(error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("draft task failed: {error}"),
        )),
    }
}

/// Rejects a draft edge that names an unknown schema or peer draft before the write.
fn validate_draft_targets(
    draft: &DraftFnRecord,
    known_schemas: &[String],
    known_drafts: &[String],
) -> Result<(), String> {
    for edge in &draft.edges {
        match edge.target_kind.as_str() {
            "schema" => {
                if !known_schemas.iter().any(|id| id == &edge.target_id) {
                    return Err(format!(
                        "edge {:?} targets unknown schema {:?}",
                        edge.id, edge.target_id
                    ));
                }
            }
            "draft" => {
                if !known_drafts.iter().any(|id| id == &edge.target_id) {
                    return Err(format!(
                        "edge {:?} targets unknown draft {:?}",
                        edge.id, edge.target_id
                    ));
                }
            }
            other => {
                return Err(format!(
                    "edge {:?} has invalid targetKind {:?}",
                    edge.id, other
                ))
            }
        }
    }
    Ok(())
}

/// Lists every draft in one store-backed scope, in creation order.
async fn scoped_drafts(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let listed = tokio::task::spawn_blocking(move || store.list_drafts(Path::new(&root))).await;
    match listed {
        Ok(Ok(drafts)) => Json(json!({ "drafts": drafts })).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not list drafts: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("draft task failed: {error}"),
        ),
    }
}

/// Creates one draft, assigning missing ids and rejecting an unknown schema target.
async fn create_scoped_draft(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(mut draft): Json<DraftFnRecord>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    draft = draft.normalized();
    draft.ensure_ids();
    if let Err(message) = draft.validate() {
        return error_response(StatusCode::BAD_REQUEST, message);
    }
    let known_schemas = match known_schema_ids(Arc::clone(&store), root.clone()).await {
        Ok(known) => known,
        Err(response) => return response,
    };
    let known_drafts = match known_draft_ids(Arc::clone(&store), root.clone()).await {
        Ok(known) => known,
        Err(response) => return response,
    };
    if let Err(message) = validate_draft_targets(&draft, &known_schemas, &known_drafts) {
        return error_response(StatusCode::BAD_REQUEST, message);
    }
    let write = draft;
    let created =
        tokio::task::spawn_blocking(move || store.create_draft(Path::new(&root), &write)).await;
    match created {
        Ok(Ok(CreateDraftOutcome::Created(draft))) => {
            if let Some(response) = refresh_after_schema_write(&state) {
                return response;
            }
            (StatusCode::CREATED, Json(json!({ "draft": draft }))).into_response()
        }
        Ok(Ok(CreateDraftOutcome::Duplicate)) => {
            error_response(StatusCode::CONFLICT, "draft id already exists".to_owned())
        }
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not create draft: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("draft task failed: {error}"),
        ),
    }
}

/// Replaces one draft's inputs, steps and edges while keeping its id and position.
async fn update_scoped_draft(
    State(state): State<Arc<AppState>>,
    AxumPath((id, fn_id)): AxumPath<(String, String)>,
    Json(mut draft): Json<DraftFnRecord>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !draft.id.trim().is_empty() && draft.id.trim() != fn_id {
        return error_response(
            StatusCode::BAD_REQUEST,
            "draft id in the body must match the path".to_owned(),
        );
    }
    draft.id = fn_id.clone();
    draft = draft.normalized();
    draft.ensure_ids();
    if let Err(message) = draft.validate() {
        return error_response(StatusCode::BAD_REQUEST, message);
    }

    let lookup_store = Arc::clone(&store);
    let lookup_root = root.clone();
    let lookup_id = fn_id.clone();
    let existing =
        tokio::task::spawn_blocking(move || store.get_draft(Path::new(&lookup_root), &lookup_id))
            .await;
    match existing {
        Ok(Ok(Some(_))) => {}
        Ok(Ok(None)) => return error_response(StatusCode::NOT_FOUND, "draft not found".to_owned()),
        Ok(Err(error)) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("could not read draft: {error}"),
            )
        }
        Err(error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("draft task failed: {error}"),
            )
        }
    }

    let known_schemas = match known_schema_ids(Arc::clone(&lookup_store), root.clone()).await {
        Ok(known) => known,
        Err(response) => return response,
    };
    let known_drafts = match known_draft_ids(Arc::clone(&lookup_store), root.clone()).await {
        Ok(known) => known,
        Err(response) => return response,
    };
    if let Err(message) = validate_draft_targets(&draft, &known_schemas, &known_drafts) {
        return error_response(StatusCode::BAD_REQUEST, message);
    }
    let write = draft;
    let updated =
        tokio::task::spawn_blocking(move || lookup_store.upsert_draft(Path::new(&root), &write))
            .await;
    match updated {
        Ok(Ok(draft)) => {
            if let Some(response) = refresh_after_schema_write(&state) {
                return response;
            }
            Json(json!({ "draft": draft })).into_response()
        }
        Ok(Err(error)) => error_response(
            StatusCode::BAD_REQUEST,
            format!("could not update draft: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("draft task failed: {error}"),
        ),
    }
}

/// Deletes one draft and its child rows.
async fn delete_scoped_draft(
    State(state): State<Arc<AppState>>,
    AxumPath((id, fn_id)): AxumPath<(String, String)>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let removed =
        tokio::task::spawn_blocking(move || store.delete_draft(Path::new(&root), &fn_id)).await;
    match removed {
        Ok(Ok(DeleteDraftOutcome::Deleted(draft))) => {
            if let Some(response) = refresh_after_schema_write(&state) {
                return response;
            }
            Json(json!({ "ok": true, "deleted": draft.id })).into_response()
        }
        Ok(Ok(DeleteDraftOutcome::NotFound)) => {
            error_response(StatusCode::NOT_FOUND, "draft not found".to_owned())
        }
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not delete draft: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("draft task failed: {error}"),
        ),
    }
}

/// Resolves a directory to its stored blueprint and scope id.
async fn workspace_blueprint(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(query): axum::extract::Query<WorkspaceBlueprintQuery>,
) -> Response {
    let requested = query.path.trim().to_owned();
    if requested.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "path is required".to_owned());
    }
    let canonical = match PathBuf::from(&requested).canonicalize() {
        Ok(path) if path.is_dir() => path,
        _ => return error_response(StatusCode::NOT_FOUND, "project not found".to_owned()),
    };
    let key = match fnscope_store::canonical_root(&canonical) {
        Ok(key) => key,
        Err(_) => return error_response(StatusCode::NOT_FOUND, "project not found".to_owned()),
    };
    let Some(store) = state.registry.store() else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    let lookup = key.clone();
    let loaded = tokio::task::spawn_blocking(move || store.blueprint(Path::new(&lookup))).await;
    match loaded {
        Ok(Ok(Some(project))) => {
            let scope_id = workspace::scope_id_for_root(&key);
            Json(json!({ "ok": true, "scopeId": scope_id, "project": project })).into_response()
        }
        Ok(Ok(None)) => error_response(StatusCode::NOT_FOUND, "project not found".to_owned()),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not read blueprint: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("blueprint task failed: {error}"),
        ),
    }
}

/// Longest a project delete waits for a cancelled turn to leave the loop.
const DELETE_CANCEL_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// Polls until no turn for `root` is live, or the bounded budget expires.
async fn wait_for_idle(runs: &agent::runs::AgentRuns, root: &str, budget: std::time::Duration) {
    let deadline = tokio::time::Instant::now() + budget;
    while runs.active_for_root(root) > 0 && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

/// Removes one scanned project from the store; source files are untouched.
async fn remove_scope(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(root) = scope.project_root.clone() else {
        return error_response(
            StatusCode::BAD_REQUEST,
            "only scanned projects stored in the database can be removed".to_owned(),
        );
    };
    let Some(store) = state.registry.store() else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    // A live turn keeps stepping and writing; its own rescan would re-register the
    // project we are about to forget. Cancel first, then wait a bounded moment so
    // the loop observes the token before the rows disappear.
    let root_key = fnscope_store::canonical_root(&scope.scan_root).unwrap_or_default();
    state.turns.cancel_project(&session_scope_key(&scope));
    if !root_key.is_empty() {
        state.runs.cancel_root(&root_key);
        wait_for_idle(&state.runs, &root_key, DELETE_CANCEL_WAIT).await;
    }
    // Spill folders are keyed by execution scope and those scope rows cascade
    // with the project, so remove them before forgetting it.
    crate::workspace::remove_project_spill(&store, &root);
    let removed = tokio::task::spawn_blocking(move || store.forget(Path::new(&root))).await;
    match removed {
        Ok(Ok(true)) => {
            state.opencode.cleanup_project(&id);
            state.engines.cleanup_project(&id);
            Json(json!({ "ok": true, "removed": id })).into_response()
        }
        Ok(Ok(false)) => error_response(
            StatusCode::NOT_FOUND,
            "project is not in the store".to_owned(),
        ),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not remove project: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("remove task failed: {error}"),
        ),
    }
}

/// Compatibility route: serves the workspace's default scope graph.
async fn fn_graph(State(state): State<Arc<AppState>>) -> Response {
    let default_scope = state.registry.default_scope();
    graph_for_scope(&state, &default_scope).await
}

/// Request body for one native tool call through the MCP bridge.
#[derive(Deserialize)]
struct AgentToolCallRequest {
    /// Native tool name, e.g. `workspace.write_file`.
    name: String,
    /// Validated by the tool's own advertised schema at dispatch time.
    #[serde(default)]
    arguments: Value,
    /// Turn mode the caller runs under; `plan` rejects mutating calls.
    #[serde(default)]
    mode: Option<String>,
    /// Access level the caller runs under (`full` or `limited`).
    #[serde(default)]
    access: Option<String>,
}

/// Optional watcher id carried by the MCP routes' query string.
#[derive(Default, Deserialize)]
struct AgentMcpQuery {
    /// Watcher profile whose read-only policy bounds this tool surface.
    #[serde(default)]
    watcher: Option<String>,
}

/// Builds the native-tool bridge context for one registered project scope.
///
/// When `watcher` is present the context is forced to that watcher's plan-mode,
/// read-only, allowlisted policy regardless of the caller's own headers or body.
fn mcp_context(
    state: &AppState,
    scope: &ScopeConfig,
    watcher: Option<&str>,
) -> Result<agent::mcp_bridge::McpContext, Response> {
    let Some(store) = state.registry.store() else {
        return Err(error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        ));
    };
    let watcher = watcher.map(str::trim).filter(|value| !value.is_empty());
    let watcher_key = watcher.map(|id| agent::opencode::watcher_scope_key(&scope.id, id));
    let tracer = watcher_key
        .as_deref()
        .and_then(|key| state.opencode.active_tracer(key))
        .or_else(|| state.engines.active_tracer(&scope.id))
        .or_else(|| state.opencode.active_tracer(&scope.id));
    let tool_scope_id = tracer
        .as_ref()
        .map(|tracer| tracer.scope_id().to_owned())
        .unwrap_or_else(|| scope.id.clone());
    let main_session_id = store
        .get_assistant_session(&session_scope_key(&scope))
        .ok()
        .flatten()
        .map(|session| session.id)
        .unwrap_or_default();
    let mut session_id = main_session_id.clone();
    let mut mode = store
        .get_agent_scope(&main_session_id, &tool_scope_id)
        .ok()
        .flatten()
        .map(|scope| scope.mode)
        .unwrap_or_else(|| "build".to_owned());
    let mut access = "full".to_owned();
    let mut allowed_tools = Vec::new();
    let mut read_only = false;
    if let Some(watcher_id) = watcher {
        let profile = store
            .get_watcher_profile(watcher_id)
            .map_err(|error| {
                error_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("could not load the watcher policy: {error}"),
                )
            })?
            .ok_or_else(|| {
                error_response(
                    StatusCode::NOT_FOUND,
                    format!("unknown watcher: {watcher_id}"),
                )
            })?;
        if let Some(session) = store
            .get_assistant_session_for_owner(
                &session_scope_key(&scope),
                &watchers::session_owner(watcher_id),
            )
            .ok()
            .flatten()
        {
            session_id = session.id;
        }
        mode = "plan".to_owned();
        access = "limited".to_owned();
        allowed_tools = watchers::resolve_allowed_tools(&profile);
        read_only = true;
    }
    let ui: Arc<dyn agent::ui_bridge::UiBridgeTransport> = state.ui_bridge().unwrap_or_else(|| {
        Arc::new(agent::ui_bridge::SseUiBridge::new(
            Arc::clone(&store),
            session_id.clone(),
            tool_scope_id.clone(),
        ))
    });
    Ok(agent::mcp_bridge::McpContext {
        scope_id: scope.id.clone(),
        tool_scope_id,
        root: scope.scan_root.clone(),
        terminal: Arc::clone(&state.terminal),
        store,
        ui,
        tool_mode: state.opencode.tool_mode(),
        session_id,
        mode,
        access,
        allowed_tools,
        read_only,
        rescan: Some(Arc::clone(&state.rescan)),
    })
}

/// Lists the backend-executable native tools for one project scope over MCP.
async fn scoped_agent_tools(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<AgentMcpQuery>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let ctx = match mcp_context(&state, &scope, query.watcher.as_deref()) {
        Ok(ctx) => ctx,
        Err(response) => return response,
    };
    let listed = tokio::task::spawn_blocking(move || agent::mcp_bridge::list_tools(&ctx)).await;
    match listed {
        Ok(value) => Json(value).into_response(),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("agent tool list task failed: {error}"),
        ),
    }
}

/// Executes one native tool for an external MCP host without a browser turn.
async fn scoped_agent_tool_call(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<AgentMcpQuery>,
    Json(request): Json<AgentToolCallRequest>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let ctx = match mcp_context(&state, &scope, query.watcher.as_deref()) {
        Ok(ctx) => ctx,
        Err(response) => return response,
    };
    let name = request.name.trim().to_owned();
    if name.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "tool name is required".to_owned());
    }
    // Unknown access levels are rejected so a typo never silently runs as full.
    if let Some(access) = request.access.as_deref().map(str::trim) {
        if !matches!(access, "" | "full" | "limited") {
            return error_response(
                StatusCode::BAD_REQUEST,
                format!("unknown access level: {access}"),
            );
        }
    }
    let arguments = if request.arguments.is_null() {
        json!({})
    } else {
        request.arguments
    };
    let mutating = agent::opencode::tool_is_mutating(&name, &arguments);
    // Plan mode is read-only: the stateless route cannot ask for an approval, so
    // reject a mutating call instead of dispatching it silently.
    if request
        .mode
        .as_deref()
        .is_some_and(agent::mode::is_plan_mode)
        && mutating
    {
        return error_response(
            StatusCode::FORBIDDEN,
            format!("tool {name} mutates the project and plan mode is read-only"),
        );
    }
    // `code.run` itself has no outer effect, so it is never rejected here; the
    // same mode/access pair is handed to Code Mode so every nested call still
    // obeys plan/limited policy inside the script.
    let mode = request.mode;
    let access = request.access;
    let called = tokio::task::spawn_blocking(move || {
        agent::mcp_bridge::call_tool_with_mode_access(
            &ctx,
            &name,
            arguments,
            mode.as_deref(),
            access.as_deref(),
        )
    })
    .await;
    match called {
        Ok(value) => {
            let ok = value.get("ok").and_then(Value::as_bool).unwrap_or(false);
            if mutating && ok {
                // A CLI dispatcher call does not ride the OpenCode SSE rescan path;
                // refresh now so the graph and UI reflect the mutation.
                let coordinator = Arc::clone(&state.rescan);
                let _ =
                    tokio::task::spawn_blocking(move || coordinator.rescan_all("agent-tool")).await;
            }
            Json(value).into_response()
        }
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("agent tool call task failed: {error}"),
        ),
    }
}

/// Serves stateless MCP Streamable HTTP JSON-RPC for one project scope.
///
/// The desktop, CLI and browser servers all expose this endpoint, so OpenCode
/// connects directly to the live server without needing a CLI binary or child
/// stdio bridge.
async fn scoped_agent_mcp(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<AgentMcpQuery>,
    Json(body): Json<Value>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let ctx = match mcp_context(&state, &scope, query.watcher.as_deref()) {
        Ok(ctx) => ctx,
        Err(response) => return response,
    };
    let tracer = state
        .engines
        .active_tracer(&id)
        .or_else(|| state.opencode.active_tracer(&id));
    let handled = tokio::task::spawn_blocking(move || -> Option<Value> {
        let tracer = tracer.as_deref();
        if body.is_array() {
            let responses: Vec<Value> = body
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|item| agent::mcp_bridge::handle_traced_json_rpc(&ctx, item, tracer))
                .collect();
            (!responses.is_empty()).then_some(Value::Array(responses))
        } else {
            agent::mcp_bridge::handle_traced_json_rpc(&ctx, &body, tracer)
        }
    })
    .await;
    match handled {
        Ok(Some(value)) => Json(value).into_response(),
        Ok(None) => StatusCode::ACCEPTED.into_response(),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("agent MCP task failed: {error}"),
        ),
    }
}

/// MCP Streamable HTTP clients may probe GET/DELETE for server push; this stateless
/// tools-only endpoint advertises no stream by answering 405 as the spec allows.
async fn scoped_agent_mcp_no_stream() -> Response {
    StatusCode::METHOD_NOT_ALLOWED.into_response()
}

/// Additive route: serves one whitelisted scope's validated graph.
async fn scoped_fn_graph(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    graph_for_scope(&state, &id).await
}

/// Loads and serializes a graph, validating it before any text reaches the UI (D-8).
async fn graph_for_scope(state: &AppState, scope_id: &str) -> Response {
    let Some(scope) = state.registry.scope(scope_id) else {
        return unknown_scope(scope_id);
    };
    match state.registry.load(&scope).await {
        Ok(graph) => match serde_json::to_string(graph.as_ref()) {
            Ok(body) => {
                (StatusCode::OK, [("content-type", "application/json")], body).into_response()
            }
            Err(error) => error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("cannot encode manifest: {error}"),
            ),
        },
        Err(error) => error_response(error.status(), error.message()),
    }
}

/// Emits a JSON error body without ever panicking.
fn error_response(status: StatusCode, message: String) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

/// 404 for a scope id that is not in the registry; the id is never resolved as a path.
fn unknown_scope(id: &str) -> Response {
    error_response(StatusCode::NOT_FOUND, format!("unknown scope: {id}"))
}

/// Compatibility route: invokes against the workspace's default scope.
async fn invoke(
    State(state): State<Arc<AppState>>,
    Json(request): Json<InvokeRequest>,
) -> Response {
    let default_scope = state.registry.default_scope();
    invoke_in_scope(&state, &default_scope, request).await
}

/// Compatibility stream: NDJSON stages, then the final response.
async fn invoke_stream(
    State(state): State<Arc<AppState>>,
    Json(request): Json<InvokeRequest>,
) -> Response {
    let default_scope = state.registry.default_scope();
    stream_in_scope(state, default_scope, request)
}

/// Additive route: invokes only inside one whitelisted scope.
async fn scoped_invoke(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(request): Json<InvokeRequest>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    invoke_in_scope(&state, &id, request).await
}

/// Additive stream: validates the scope before sending any stage.
async fn scoped_invoke_stream(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(request): Json<InvokeRequest>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    stream_in_scope(state, id, request)
}

/// Validates the scope, then emits progress from a detached task.
fn stream_in_scope(state: Arc<AppState>, scope_id: String, request: InvokeRequest) -> Response {
    if state.registry.scope(&scope_id).is_none() {
        return unknown_scope(&scope_id);
    }
    let (sender, receiver) = mpsc::channel::<Result<Bytes, Infallible>>(8);
    tokio::spawn(async move {
        let result = invoke_result(&state, &scope_id, request, Some(&sender)).await;
        let event = match result {
            Ok(response) => json!({ "stage": "done", "response": response }),
            Err(response) => json!({
                "stage": "failed",
                "error": response
                    .status()
                    .canonical_reason()
                    .unwrap_or("invoke failed"),
            }),
        };
        send_stream_event(&sender, event).await;
    });
    let body = Body::from_stream(ReceiverStream::new(receiver));
    (
        [
            (header::CONTENT_TYPE, "application/x-ndjson"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response()
}

/// Dispatches an invocation to the simulator or to a bounded language process.
async fn invoke_in_scope(state: &AppState, scope_id: &str, request: InvokeRequest) -> Response {
    match invoke_result(state, scope_id, request, None).await {
        Ok(response) => Json(response).into_response(),
        Err(response) => response,
    }
}

/// Shared invoke path; streaming passes a sender so stages arrive before the result.
async fn invoke_result(
    state: &AppState,
    scope_id: &str,
    request: InvokeRequest,
    progress: Option<&mpsc::Sender<Result<Bytes, Infallible>>>,
) -> Result<InvokeResponse, Response> {
    let started = Instant::now();
    let request_fn_id = request.fn_id.clone();

    let Some(scope) = state.registry.scope(scope_id) else {
        return Err(unknown_scope(scope_id));
    };
    send_stage(progress, "loading").await;
    let graph = match state.registry.load(&scope).await {
        Ok(graph) => graph,
        Err(error) => {
            return Ok(InvokeResponse {
                ok: false,
                fn_id: Some(request_fn_id),
                error: Some(error.message()),
                duration_ms: started.elapsed().as_secs_f64() * 1000.0,
                ..Default::default()
            });
        }
    };
    send_stage(progress, "preparing").await;

    let simulated = simulate(&graph, &request);
    let configured = state.registry.invoke_mode(&scope);
    let mode = match request.live {
        Some(false) => InvokeMode::Simulate,
        Some(true) if configured == InvokeMode::Simulate => live_mode_for(&graph, &request),
        Some(true) => configured,
        None => configured,
    };
    let mut response = match mode {
        InvokeMode::Simulate => simulated.clone(),
        mode => {
            // The permit is moved into the blocking task so the slot is released only
            // after the language process tree has been waited for or timed out.
            let permit = match Arc::clone(&state.runner_slots).try_acquire_owned() {
                Ok(permit) => permit,
                Err(_) => {
                    let reason = runner::failure_message(
                        mode,
                        &runner::Failure::preflight(
                            "too many concurrent live invocations; try again",
                        ),
                    );
                    return Ok(fallback_for(simulated, &reason));
                }
            };
            send_stage(progress, "running").await;
            let scratch_base = scratch_base_for(mode, &scope.manifest_path);
            let scan_root = scope.scan_root.clone();
            match tokio::task::spawn_blocking(move || {
                let _permit = permit;
                let target = runner::RunTarget::from_graph(&graph, &request, &scan_root)
                    .map_err(runner::Failure::preflight)?;
                runner::invoke(mode, &target, &runner::RunLimits::default(), &scratch_base)
            })
            .await
            {
                Ok(Ok(envelope)) => envelope.into(),
                Ok(Err(failure)) => {
                    let reason = runner::failure_message(mode, &failure);
                    fallback_for(simulated.clone(), &reason)
                }
                Err(join_error) => {
                    let reason = runner::failure_message(
                        mode,
                        &runner::Failure::execution(format!("task panicked: {join_error}")),
                    );
                    fallback_for(simulated.clone(), &reason)
                }
            }
        }
    };

    // Keep the deterministic steps and overlay whatever the harness observed.
    let mut trace = simulated.trace.clone();
    trace.extend(response.trace);
    response.trace = trace;
    response.fn_id = Some(request_fn_id.clone());
    for entry in response.trace.values_mut() {
        if entry.fn_id.is_none() {
            entry.fn_id = Some(request_fn_id.clone());
        }
    }

    response.duration_ms = started.elapsed().as_secs_f64() * 1000.0;
    Ok(response)
}

/// Serialize one NDJSON event; a closed channel means the client left.
async fn send_stream_event(sender: &mpsc::Sender<Result<Bytes, Infallible>>, event: Value) {
    let mut line =
        serde_json::to_vec(&event).unwrap_or_else(|_| b"{\"stage\":\"failed\"}".to_vec());
    line.push(b'\n');
    let _ = sender.send(Ok(Bytes::from(line))).await;
}

/// Emit one progress stage when the caller is streaming.
async fn send_stage(progress: Option<&mpsc::Sender<Result<Bytes, Infallible>>>, stage: &str) {
    if let Some(sender) = progress {
        send_stream_event(sender, json!({ "stage": stage })).await;
    }
}

/// Keeps the simulated payload but records why live execution was unavailable.
fn fallback_for(mut simulated: InvokeResponse, reason: &str) -> InvokeResponse {
    simulated.error = Some(reason.to_owned());
    simulated
}

/// Node scratch must stay visible to a Windows Node launched from WSL; other
/// harnesses get the system temp directory.
fn scratch_base_for(mode: InvokeMode, manifest_path: &Path) -> PathBuf {
    if let Some(value) = std::env::var_os("FNSCOPE_INVOKE_SCRATCH") {
        if !value.is_empty() {
            return PathBuf::from(value);
        }
    }
    match mode {
        InvokeMode::Node => manifest_path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| std::env::temp_dir())),
        _ => std::env::temp_dir(),
    }
}

/// Returns the effective AI settings with the key masked.
async fn ai_settings_get(State(state): State<Arc<AppState>>) -> Json<ai_settings::AiSettingsView> {
    Json(ai_view(&state))
}

/// Saves browser-entered settings and applies them without a restart.
async fn ai_settings_put(
    State(state): State<Arc<AppState>>,
    Json(update): Json<ai_settings::AiSettingsUpdate>,
) -> Response {
    if let Err(message) = ai_settings::validate_update(&update) {
        return error_response(StatusCode::BAD_REQUEST, message);
    }
    if let Err(message) = ai_settings::save(&state.ai_config_path, update) {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, message);
    }
    reload_ai(&state);
    Json(ai_view(&state)).into_response()
}

/// Removes the saved file, falling back to environment variables or defaults.
async fn ai_settings_delete(State(state): State<Arc<AppState>>) -> Response {
    if let Err(message) = ai_settings::clear(&state.ai_config_path) {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, message);
    }
    reload_ai(&state);
    Json(ai_view(&state)).into_response()
}

/// Request payload for refreshing `/models` for a saved or draft provider profile.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProviderModelsRequest {
    /// Saved profile id whose stored URL/key serve as fallbacks when omitted.
    #[serde(default)]
    profile_id: Option<String>,
    /// Draft or explicit OpenAI-compatible base URL.
    #[serde(default)]
    base_url: Option<String>,
    /// Optional API key override; blank reuses the saved profile's key.
    #[serde(default)]
    api_key: Option<String>,
}

/// Response payload for `POST /api/ai/profiles/models`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProviderModelsResponse {
    ok: bool,
    models: Vec<agent::curated::ModelOption>,
    #[serde(skip_serializing_if = "Option::is_none")]
    profile: Option<ai_settings::ProviderProfileView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// Lists all saved provider profiles with API keys masked.
async fn ai_profiles_list(State(state): State<Arc<AppState>>) -> Response {
    let view = ai_view(&state);
    Json(serde_json::json!({
        "profiles": view.profiles,
        "activeProfileId": view.active_profile_id,
    }))
    .into_response()
}

/// Creates a reusable provider profile in `ai.json`.
async fn ai_profile_create(
    State(state): State<Arc<AppState>>,
    Json(update): Json<ai_settings::ProviderProfileUpdate>,
) -> Response {
    if let Err(message) = ai_settings::validate_profile_update(&update) {
        return error_response(StatusCode::BAD_REQUEST, message);
    }
    match ai_settings::upsert_profile(&state.ai_config_path, None, update) {
        Ok((profile, should_reload)) => {
            if should_reload {
                reload_ai(&state);
            }
            (
                StatusCode::CREATED,
                Json(serde_json::json!({
                    "profile": profile,
                    "settings": ai_view(&state),
                })),
            )
                .into_response()
        }
        Err(message) => error_response(StatusCode::INTERNAL_SERVER_ERROR, message),
    }
}

/// Updates one saved provider profile, syncing live settings when it is active.
async fn ai_profile_update(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(update): Json<ai_settings::ProviderProfileUpdate>,
) -> Response {
    if let Err(message) = ai_settings::validate_profile_update(&update) {
        return error_response(StatusCode::BAD_REQUEST, message);
    }
    match ai_settings::upsert_profile(&state.ai_config_path, Some(&id), update) {
        Ok((profile, should_reload)) => {
            if should_reload {
                reload_ai(&state);
            }
            Json(serde_json::json!({
                "profile": profile,
                "settings": ai_view(&state),
            }))
            .into_response()
        }
        Err(message) if message.starts_with("unknown provider profile:") => {
            error_response(StatusCode::NOT_FOUND, message)
        }
        Err(message) => error_response(StatusCode::INTERNAL_SERVER_ERROR, message),
    }
}

/// Deletes one saved provider profile without erasing the active fallback config.
async fn ai_profile_delete(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    match ai_settings::delete_profile(&state.ai_config_path, &id) {
        Ok(_) => {
            reload_ai(&state);
            Json(ai_view(&state)).into_response()
        }
        Err(message) if message.starts_with("unknown provider profile:") => {
            error_response(StatusCode::NOT_FOUND, message)
        }
        Err(message) => error_response(StatusCode::INTERNAL_SERVER_ERROR, message),
    }
}

/// Activates a saved provider profile immediately without restarting the server.
async fn ai_profile_activate(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    body: Option<Json<ai_settings::ActivateProfileRequest>>,
) -> Response {
    let request = body.map(|Json(req)| req).unwrap_or_default();
    match ai_settings::activate_profile(&state.ai_config_path, &id, request) {
        Ok(_) => {
            reload_ai(&state);
            Json(ai_view(&state)).into_response()
        }
        Err(message) if message.starts_with("unknown provider profile:") => {
            error_response(StatusCode::NOT_FOUND, message)
        }
        Err(message) if message.starts_with("thinking must be") => {
            error_response(StatusCode::BAD_REQUEST, message)
        }
        Err(message) => error_response(StatusCode::INTERNAL_SERVER_ERROR, message),
    }
}

/// Fetches OpenAI-compatible `/models` for a saved or draft provider profile.
async fn ai_profile_models(
    State(state): State<Arc<AppState>>,
    Json(request): Json<ProviderModelsRequest>,
) -> Response {
    let (base_url, api_key) = match ai_settings::resolve_profile_endpoint(
        &state.ai_config_path,
        request.profile_id.as_deref(),
        request.base_url.as_deref(),
        request.api_key.as_deref(),
    ) {
        Ok(resolved) => resolved,
        Err(message) => return error_response(StatusCode::BAD_REQUEST, message),
    };
    let fetched = tokio::task::spawn_blocking(move || {
        agent::curated::fetch_provider_models(&base_url, api_key.as_deref(), Duration::from_secs(6))
    })
    .await;
    match fetched {
        Ok(Ok(models)) => {
            let saved_profile = if let Some(profile_id) = request
                .profile_id
                .as_deref()
                .map(str::trim)
                .filter(|id| !id.is_empty())
            {
                let ids: Vec<String> = models.iter().map(|entry| entry.id.clone()).collect();
                ai_settings::save_profile_models(&state.ai_config_path, profile_id, ids)
                    .ok()
                    .flatten()
            } else {
                None
            };
            Json(ProviderModelsResponse {
                ok: true,
                models,
                profile: saved_profile,
                error: None,
            })
            .into_response()
        }
        Ok(Err(message)) => (
            StatusCode::BAD_GATEWAY,
            Json(ProviderModelsResponse {
                ok: false,
                models: Vec::new(),
                profile: None,
                error: Some(message),
            }),
        )
            .into_response(),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("model fetch task failed: {error}"),
        ),
    }
}

/// Performs a tiny model request without any project source in the prompt.
async fn ai_test(State(state): State<Arc<AppState>>) -> Response {
    let backend = state
        .ai
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .backend
        .clone();
    let Some(backend) = backend else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(AiTestResponse {
                ok: false,
                message: None,
                error: Some("AI is not configured yet — save a URL and key first".to_owned()),
                latency_ms: 0.0,
            }),
        )
            .into_response();
    };
    let started = Instant::now();
    let system = "You are a connection test. Reply with the single word OK.";
    let answered =
        tokio::task::spawn_blocking(move || backend.answer(system, &[], "Reply with OK.", None))
            .await;
    let latency_ms = started.elapsed().as_secs_f64() * 1000.0;
    match answered {
        Ok(Ok(message)) => Json(AiTestResponse {
            ok: true,
            message: Some(message),
            error: None,
            latency_ms,
        })
        .into_response(),
        Ok(Err(message)) => (
            StatusCode::BAD_GATEWAY,
            Json(AiTestResponse {
                ok: false,
                message: None,
                error: Some(message),
                latency_ms,
            }),
        )
            .into_response(),
        Err(error) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(AiTestResponse {
                ok: false,
                message: None,
                error: Some(format!("AI test task failed: {error}")),
                latency_ms,
            }),
        )
            .into_response(),
    }
}

/// Replaces the runtime after a settings write.
fn reload_ai(state: &AppState) {
    let runtime = load_ai_runtime(&state.ai_config_path);
    state
        .engines
        .apply_preference(&runtime.settings.agent_runtime);
    state.opencode.apply_tool_mode(&runtime.settings.tool_mode);
    *state
        .ai
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = runtime;
}

/// Builds the masked settings view from runtime state.
fn ai_view(state: &AppState) -> ai_settings::AiSettingsView {
    let runtime = state
        .ai
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut view = runtime.settings.view(runtime.error.clone());
    let opencode = state.opencode.status();
    let engines = state.engines.list();
    view.agent_runtime = engines.active;
    view.agent_runtime_preference = engines.preference;
    view.tool_mode = state.opencode.tool_mode();
    view.tool_mode_env_override = state.opencode.tool_mode_env_override().is_some();
    view.opencode_model_env_override = state.opencode.model_env_override();
    let (cli_available, cli_binary, cli_reason) = agent::opencode::fnscope_cli_status();
    view.cli_available = cli_available;
    view.cli_binary = cli_binary;
    view.cli_reason = cli_reason;
    view.opencode_available = opencode.available;
    view.opencode_binary = opencode.binary;
    view.opencode_reason = opencode.reason;
    view
}

/// Result of a connection test.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct AiTestResponse {
    /// True when the model answered.
    ok: bool,
    /// Model reply when `ok`.
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
    /// Readable failure when not `ok`.
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    /// Wall-clock duration of the test request.
    latency_ms: f64,
}

/// Compatibility route: asks the assistant about a function in the default scope.
async fn assistant_compat(
    State(state): State<Arc<AppState>>,
    Json(request): Json<assistant::AssistantRequest>,
) -> Response {
    let default_scope = state.registry.default_scope();
    answer_via_task(&state, &default_scope, request).await
}

/// Additive route: answers only inside one whitelisted scope.
async fn scoped_assistant(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(request): Json<assistant::AssistantRequest>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    answer_via_task(&state, &id, request).await
}

/// Runs one assistant turn on its own task so client aborts cannot drop the
/// turn lease while blocking archive/model work is still running.
async fn answer_via_task(
    state: &Arc<AppState>,
    scope_id: &str,
    request: assistant::AssistantRequest,
) -> Response {
    let state = Arc::clone(state);
    let scope_id = scope_id.to_owned();
    match tokio::spawn(async move { answer_in_scope(&state, &scope_id, request).await }).await {
        Ok(response) => response,
        Err(error) => assistant_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("assistant task failed: {error}"),
        ),
    }
}

/// Body of `POST /api/scopes/{id}/assistant/activity`.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AssistantActivityBody {
    /// typing | focus | send | edit; omitted or unknown reads as typing.
    #[serde(default)]
    kind: Option<String>,
}

/// POST /api/scopes/{id}/assistant/activity - human presence ping that pauses countdowns.
async fn scoped_assistant_activity(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<AssistantActivityBody>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let kind = body
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|value| matches!(*value, "typing" | "focus" | "send" | "edit"))
        .unwrap_or("typing");
    let paused = state.watcher_presence.activity(&scope.id, kind);
    Json(json!({ "ok": true, "paused": paused })).into_response()
}

/// Sends the bounded selected-function context to the configured backend.
///
/// The question is appended last so the fixed system prompt and supplied facts
/// stay together; nothing outside the selected neighbourhood reaches the model.
async fn answer_in_scope(
    state: &Arc<AppState>,
    scope_id: &str,
    request: assistant::AssistantRequest,
) -> Response {
    answer_in_scope_with_turn(state, scope_id, request, None).await
}

/// Runs one assistant turn inside an already-owned controller lease when supplied.
async fn answer_in_scope_with_turn(
    state: &Arc<AppState>,
    scope_id: &str,
    request: assistant::AssistantRequest,
    preacquired: Option<agent::turns::TurnLease>,
) -> Response {
    let Some(scope) = state.registry.scope(scope_id) else {
        return unknown_scope(scope_id);
    };
    // A sub-agent (or watcher) session is read-only: only the orchestrator may steer it.
    if let Some(target) = request
        .target_session_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let Some(store) = state.registry.store() else {
            return unknown_scope(scope_id);
        };
        match store.get_agent_session(&scope.id, target) {
            Ok(Some(session)) if session.interaction_mode != "interactive" => {
                return assistant_error(
                    StatusCode::FORBIDDEN,
                    format!(
                        "session {target} is read-only ({}); message the orchestrator to steer it",
                        session.interaction_mode
                    ),
                )
            }
            Ok(Some(_)) => {}
            Ok(None) => {
                return assistant_error(StatusCode::NOT_FOUND, format!("unknown session: {target}"))
            }
            Err(error) => {
                return assistant_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("could not resolve the target session: {error}"),
                )
            }
        }
    }
    let question = match assistant::normalize_question(&request.question) {
        Ok(question) => question,
        Err(message) => return assistant_error(StatusCode::BAD_REQUEST, message),
    };
    let origin = normalize_assistant_origin(request.origin.as_deref());
    let watcher_origin = origin
        .as_deref()
        .is_some_and(|value| value.starts_with("watcher:"));
    let mode = match request.mode.trim() {
        "" | "build" => "build",
        "plan" => "plan",
        other => {
            return assistant_error(
                StatusCode::BAD_REQUEST,
                format!("unknown agent mode: {other}"),
            )
        }
    };
    let access = match request.access.trim() {
        "" | "full" => "full",
        "limited" => "limited",
        other => {
            return assistant_error(
                StatusCode::BAD_REQUEST,
                format!("unknown access level: {other}"),
            )
        }
    };
    let project_key = session_scope_key(&scope);
    let lease = if let Some(lease) = preacquired {
        lease
    } else if watcher_origin {
        let origin = origin.clone();
        match state
            .turns
            .acquire_queued(
                &project_key,
                "main",
                origin.as_deref(),
                agent::turns::OwnerKind::Watcher,
            )
            .await
        {
            Ok(lease) => lease,
            Err(reason) => {
                return assistant_error(
                    StatusCode::CONFLICT,
                    format!(
                        "watcher turn was cancelled before it started ({})",
                        reason.stop_reason()
                    ),
                )
            }
        }
    } else {
        // Human turns have priority over watcher auto-continue on the main
        // conversation; queued/cancelled watcher turns wake with a stop notice.
        let displaced = state.turns.preempt_watchers(&project_key, "main");
        for watcher_id in displaced {
            state.watcher_presence.record_stop(
                &scope.id,
                &watcher_id,
                "human",
                "Stopped: the human sent a turn.",
            );
        }
        match state
            .turns
            .start_human(&project_key, "main", None)
            .await
        {
            Ok(lease) => lease,
            Err(_) => {
                return assistant_error(
                    StatusCode::CONFLICT,
                    "an assistant turn is already running for this session; wait for it to finish or stop it before sending another".to_owned(),
                )
            }
        }
    };
    // Hidden context only enters the prompt tail; `question` alone is archived.
    let mut tail_question = assistant::compose_tail_question(
        &question,
        request.focus.as_deref(),
        request.active_context.as_deref(),
    );
    let (
        backend,
        model,
        vision,
        session_token_ceiling,
        session_compaction_mode,
        provider_base_url,
        provider_api_key,
        thinking,
        model_source,
    ) = {
        let ai = state
            .ai
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        (
            ai.backend.clone(),
            ai.settings.model.clone(),
            crate::ai_settings::is_vision_model(&ai.settings.model),
            ai.settings.token_ceiling,
            ai.settings.compaction_mode.clone(),
            ai.settings.base_url.clone(),
            ai.settings.request_key(),
            ai.settings.thinking.clone(),
            ai.settings.model_source.clone(),
        )
    };
    let active_engine = state.engines.active_id();
    if backend.is_none() && active_engine == "builtin" {
        return assistant_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "assistant is not configured — open AI setup in the browser and save a URL, \
             model and key, or point FNSCOPE_LLM_BASE_URL at a local model"
                .to_owned(),
        );
    }
    let image = match request.image.as_deref() {
        Some(raw) => {
            if !vision {
                return assistant_error(
                    StatusCode::BAD_REQUEST,
                    format!("the configured model '{model}' does not accept images"),
                );
            }
            match assistant::validate_image_data_url(raw) {
                Ok(image) => Some(image.to_owned()),
                Err(message) => return assistant_error(StatusCode::BAD_REQUEST, message),
            }
        }
        None => None,
    };
    let graph = match state.registry.load(&scope).await {
        Ok(graph) => graph,
        Err(error) => return assistant_error(error.status(), error.message()),
    };
    let label = if scope.label.trim().is_empty() {
        scope.id.clone()
    } else {
        scope.label.clone()
    };
    let (mut context, summary) = if request.fn_id.trim().is_empty() {
        assistant::build_scope_context(&graph, &label)
    } else {
        match assistant::build_context(&graph, &label, &request.fn_id, &request.include) {
            Ok(context) => context,
            Err(message) => return assistant_error(StatusCode::BAD_REQUEST, message),
        }
    };
    let mut active_ids = request.include.clone();
    if !request.fn_id.trim().is_empty() {
        active_ids.push(request.fn_id.clone());
    }
    let file_paths: Vec<String> = graph
        .functions
        .iter()
        .filter(|function| active_ids.iter().any(|id| id == &function.id))
        .map(|function| function.file_path.clone())
        .collect();

    let store = state.registry.store();
    // A symbol's local graph can show zero callers while a breadcrumb points at
    // another root. Put the compact trace in the prompt so the agent knows what
    // to read before judging dead code or exploitability.
    if let (Some(store), Some(function)) = (
        store.as_ref(),
        graph
            .functions
            .iter()
            .find(|function| function.id == request.fn_id),
    ) {
        if let Ok(rows) = store.symbol_breadcrumbs(&function.name, None) {
            let trace = fnscope_model::SymbolTrace::from_rows(&function.name, rows);
            if trace.external > 0
                || trace.indirect > 0
                || !trace.exports.is_empty()
                || trace.untrusted
            {
                context.push_str("\n\nCross-scope breadcrumbs for `");
                context.push_str(&function.name);
                context.push_str("`:\n");
                for export in trace.exports.iter().take(4) {
                    context.push_str(&format!(
                        "- export via {} ({})\n",
                        export.caller_file.as_deref().unwrap_or(&export.def_file),
                        export.detail.as_deref().unwrap_or("exported")
                    ));
                }
                for caller in trace.callers.iter().take(8) {
                    let file = caller.caller_file.as_deref().unwrap_or("?");
                    let line = caller.caller_line.unwrap_or(0);
                    let name = caller.caller_name.as_deref().unwrap_or("external");
                    let boundary = caller
                        .boundary_kind
                        .as_deref()
                        .map(|kind| format!(" [untrusted {kind}]"))
                        .unwrap_or_default();
                    let kind = if caller.kind == "caller" {
                        "caller"
                    } else {
                        caller.kind.as_str()
                    };
                    context.push_str(&format!(
                        "- {kind} {file}:{line} {name} — {}{boundary}\n",
                        caller.preview.as_deref().unwrap_or("")
                    ));
                }
                if trace.external + trace.indirect > 8 {
                    context.push_str("- …more breadcrumbs in workspace.traceSymbol\n");
                }
            }
        }
    }
    if let Some(snapshot) = request.screen_snapshot.as_ref() {
        if let Some(boundary) = assistant::snapshot_boundary(&graph, snapshot) {
            context.push_str("\n\n");
            context.push_str(&fnscope_core::boundary_prompt(&boundary));
        }
        context.push_str("\n\nScreen snapshot:\n");
        context.push_str(&serde_json::to_string(snapshot).unwrap_or_else(|_| "{}".to_owned()));
    }
    // Every engine sees the same user-owned goal, active skill instructions and
    // latest per-patch plan before the turn runs.
    if let (Some(store), Some(root)) = (store.as_ref(), scope.project_root.as_deref()) {
        if let Ok(goal_context) = store.goal_context(Path::new(root)) {
            context.push_str("\n\n");
            context.push_str(&crate::agent::goal_context::render(&goal_context));
        }
    }
    if !request.context_refs.is_empty() {
        let (Some(store_ref), Some(root)) = (store.as_ref(), scope.project_root.as_deref()) else {
            return assistant_error(
                StatusCode::BAD_REQUEST,
                "context targets require a stored project scope".to_owned(),
            );
        };
        match context_refs::resolve_context_refs(
            store_ref,
            Path::new(root),
            &graph,
            &label,
            &request.context_refs,
        ) {
            Ok(block) if !block.is_empty() => {
                context.push_str("\n\n");
                context.push_str(&block);
                // A turn actually accepted with annotation context moves those
                // annotations to in-progress; resolved/dismissed history stays intact.
                annotations::mark_sent_in_progress(
                    store_ref,
                    Path::new(root),
                    &request.context_refs,
                );
            }
            Ok(_) => {
                annotations::mark_sent_in_progress(
                    store_ref,
                    Path::new(root),
                    &request.context_refs,
                );
            }
            Err(message) => return assistant_error(StatusCode::BAD_REQUEST, message),
        }
    }
    let archived = match store.as_ref() {
        Some(store) => {
            let store = Arc::clone(store);
            let session_key = session_scope_key(&scope);
            let history = request
                .history
                .iter()
                .map(|turn| (turn.role.clone(), turn.content.clone()))
                .collect::<Vec<_>>();
            let question = question.clone();
            let compaction_mode = session_compaction_mode.clone();
            let reply_to_seq = request.reply_to_seq.filter(|seq| *seq > 0);
            let reply_snippet = request
                .reply_snippet
                .as_deref()
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(|text| clip_text(text, 400));
            let origin_for_archive = origin.clone();
            match tokio::task::spawn_blocking(move || {
                persist_ask_start(
                    &store,
                    &session_key,
                    session_token_ceiling,
                    &compaction_mode,
                    &history,
                    &question,
                    reply_to_seq,
                    reply_snippet.as_deref(),
                    origin_for_archive.as_deref(),
                )
            })
            .await
            {
                Ok(Ok(archived)) => Some(archived),
                Ok(Err(error)) => {
                    return assistant_error(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("could not archive this ask: {error}"),
                    )
                }
                Err(error) => {
                    return assistant_error(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("assistant archive task failed: {error}"),
                    )
                }
            }
        }
        None => None,
    };
    if let Some(archived) = archived.as_ref() {
        lease.bind(
            &archived.session_id,
            archived.user_seq,
            archived.assistant_seq,
        );
    }

    if watcher_origin {
        // Automatic continuations keep the streak so maxConsecutiveTurns bounds them.
    } else {
        // A human ask starts a fresh watcher streak and preempts any countdown.
        note_human_watcher_activity(state, &scope.id).await;
        state
            .watcher_presence
            .human_preempt(&scope.id, "Stopped: the human sent a turn.");
    }

    // A reply quotes the archived message the user pointed at; the browser's
    // excerpt is only a fallback for the stateless/legacy path.
    let reply_excerpt = request.reply_to_seq.and_then(|seq| {
        if seq <= 0 {
            return None;
        }
        let archived_text = archived.as_ref().and_then(|archived| {
            archived
                .messages
                .iter()
                .find(|message| message.seq == seq)
                .map(|message| message.content.clone())
        });
        let text = archived_text.or_else(|| request.reply_snippet.clone())?;
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        Some(format!(
            "The user is replying to #m{seq}. That message said:\n{}",
            clip_text(text, 600)
        ))
    });
    if let Some(reply) = reply_excerpt.as_deref() {
        tail_question.push_str("\n\n");
        tail_question.push_str(reply);
    }

    let (system, history, prompt) = match archived.as_ref() {
        Some(archived) => build_archived_layers(
            archived,
            &context,
            &tail_question,
            &question,
            request.terminal_digest.as_deref(),
            &active_ids,
            &file_paths,
            &[],
        ),
        None => {
            let mut prompt = context.clone();
            if let Some(digest) = request
                .terminal_digest
                .as_deref()
                .map(str::trim)
                .filter(|digest| !digest.is_empty())
            {
                prompt.push_str("\nTerminal tail:\n");
                prompt.push_str(digest);
                prompt.push('\n');
            }
            prompt.push_str(&format!("\nQuestion: {tail_question}\n"));
            (
                assistant::system_prompt().to_owned(),
                legacy_history(&request.history),
                prompt,
            )
        }
    };

    if request.agent_loop {
        if let Some(archived) = archived.as_ref() {
            let Some(store) = store.as_ref() else {
                return assistant_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "agent loop requires the session store".to_owned(),
                );
            };
            let hidden_context = [
                request.focus.as_deref(),
                request.active_context.as_deref(),
                reply_excerpt.as_deref(),
            ]
            .into_iter()
            .flatten()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
            let agent_context = if hidden_context.is_empty() {
                context.clone()
            } else {
                format!("{context}\n\n{hidden_context}")
            };
            let run_root = fnscope_store::canonical_root(&scope.scan_root).unwrap_or_default();
            let run_scope = format!("s{}", archived.assistant_seq);
            let cancel = lease.cancel_token();
            if !run_root.is_empty() {
                state.runs.register(&run_root, &run_scope, cancel.clone());
            }
            if active_engine == "opencode" {
                if image.is_some() {
                    if !run_root.is_empty() {
                        state.runs.end(&run_root, &run_scope, &cancel);
                    }
                    return assistant_error(
                        StatusCode::BAD_REQUEST,
                        "image attachments are not supported by the OpenCode sidecar runtime yet"
                            .to_owned(),
                    );
                }
                let mut sidecar_context = agent_context.clone();
                if let Some(digest) = request
                    .terminal_digest
                    .as_deref()
                    .map(str::trim)
                    .filter(|digest| !digest.is_empty())
                {
                    sidecar_context.push_str("\n\nTerminal tail:\n");
                    sidecar_context.push_str(digest);
                }
                let root = if run_root.is_empty() {
                    scope.scan_root.clone()
                } else {
                    PathBuf::from(&run_root)
                };
                let opencode_input = agent::opencode::OpencodeTurnInput {
                    store: Arc::clone(store),
                    session_id: archived.session_id.clone(),
                    assistant_seq: archived.assistant_seq,
                    project_scope_id: scope.id.clone(),
                    mcp_base_url: format!("http://127.0.0.1:{}", state.bind.port()),
                    root,
                    mode: mode.to_owned(),
                    access: access.to_owned(),
                    question: question.clone(),
                    context: sidecar_context,
                    provider: Some(agent::opencode::OpencodeProvider {
                        base_url: provider_base_url,
                        model: model.clone(),
                        model_source,
                        api_key: provider_api_key,
                    }),
                    thinking: (!thinking.trim().is_empty()).then_some(thinking.clone()),
                    watcher_id: None,
                    allowed_tools: Vec::new(),
                    read_only: false,
                    cancel: cancel.clone(),
                    rescan: Arc::clone(&state.rescan),
                };
                let manager = Arc::clone(&state.opencode);
                let ran = tokio::task::spawn_blocking(move || {
                    agent::opencode::run_turn(&manager, opencode_input)
                })
                .await;
                if !run_root.is_empty() {
                    state.runs.end(&run_root, &run_scope, &cancel);
                }
                return match ran {
                    Ok(Ok(result)) => {
                        finish_turn_status(&lease, &result.status);
                        let turn_id = lease.id().to_owned();
                        drop(lease);
                        if result.reason == "final" {
                            spawn_wake_watchers_after_final(state, &scope, &result.answer);
                        }
                        Json(assistant::AssistantResponse {
                            ok: true,
                            turn_id: Some(turn_id),
                            answer: Some(result.answer),
                            error: None,
                            context: Some(summary),
                            session_id: Some(archived.session_id.clone()),
                            user_seq: Some(archived.user_seq),
                            assistant_seq: Some(archived.assistant_seq),
                            assistant_status: Some(result.status),
                            wrote: result.wrote,
                            model: result.model,
                            usage: result.usage,
                            duration_ms: Some(result.duration_ms),
                        })
                        .into_response()
                    }
                    Ok(Err(error)) => assistant_error(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("OpenCode sidecar failed: {error}"),
                    ),
                    Err(error) => assistant_error(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("OpenCode sidecar task failed: {error}"),
                    ),
                };
            }
            if active_engine != "builtin" {
                let Some(engine) = state.engines.external(&active_engine) else {
                    if !run_root.is_empty() {
                        state.runs.end(&run_root, &run_scope, &cancel);
                    }
                    return assistant_error(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("agent engine `{active_engine}` is not registered"),
                    );
                };
                if image.is_some() {
                    if !run_root.is_empty() {
                        state.runs.end(&run_root, &run_scope, &cancel);
                    }
                    return assistant_error(
                        StatusCode::BAD_REQUEST,
                        format!(
                            "image attachments are not supported by agent engine `{active_engine}` yet"
                        ),
                    );
                }
                let mut engine_context = agent_context.clone();
                if let Some(digest) = request
                    .terminal_digest
                    .as_deref()
                    .map(str::trim)
                    .filter(|digest| !digest.is_empty())
                {
                    engine_context.push_str("\n\nTerminal tail:\n");
                    engine_context.push_str(digest);
                }
                let root = if run_root.is_empty() {
                    scope.scan_root.clone()
                } else {
                    PathBuf::from(&run_root)
                };
                let registry = Arc::clone(&state.engines);
                let engine_id = active_engine.clone();
                let store_for_engine = Arc::clone(store);
                let session_id = archived.session_id.clone();
                let assistant_seq = archived.assistant_seq;
                let project_scope_id = scope.id.clone();
                let mcp_base_url = format!("http://127.0.0.1:{}", state.bind.port());
                let question_for_engine = question.clone();
                let mode_for_engine = mode.to_owned();
                let access_for_engine = access.to_owned();
                let cancel_for_engine = cancel.clone();
                let rescan_for_engine = Arc::clone(&state.rescan);
                let ran = tokio::task::spawn_blocking(move || {
                    let input = agent::engine::ExternalTurnInput {
                        store: store_for_engine,
                        session_id,
                        assistant_seq,
                        project_scope_id,
                        mcp_base_url,
                        root,
                        mode: mode_for_engine,
                        access: access_for_engine,
                        question: question_for_engine,
                        context: engine_context,
                        cancel: cancel_for_engine,
                        tool_transport: None,
                        engine: &engine,
                        read_only: false,
                        allowed_tools: Vec::new(),
                        watcher_id: None,
                        parent_session_id: None,
                        parent_action_id: None,
                        rescan: Some(rescan_for_engine),
                    };
                    agent::engine::run_external_turn(&registry, input)
                })
                .await;
                if !run_root.is_empty() {
                    state.runs.end(&run_root, &run_scope, &cancel);
                }
                return match ran {
                    Ok(Ok(result)) => {
                        finish_turn_status(&lease, &result.status);
                        let turn_id = lease.id().to_owned();
                        drop(lease);
                        if result.reason == "final" {
                            spawn_wake_watchers_after_final(state, &scope, &result.answer);
                        }
                        Json(assistant::AssistantResponse {
                            ok: true,
                            turn_id: Some(turn_id),
                            answer: Some(result.answer),
                            error: None,
                            context: Some(summary),
                            session_id: Some(archived.session_id.clone()),
                            user_seq: Some(archived.user_seq),
                            assistant_seq: Some(archived.assistant_seq),
                            assistant_status: Some(result.status),
                            wrote: result.wrote,
                            model: result.model,
                            usage: result.usage,
                            duration_ms: Some(result.duration_ms),
                        })
                        .into_response()
                    }
                    Ok(Err(error)) => assistant_error(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("Agent engine `{engine_id}` failed: {error}"),
                    ),
                    Err(error) => assistant_error(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("Agent engine `{engine_id}` task failed: {error}"),
                    ),
                };
            }
            let Some(backend) = backend.as_ref() else {
                if !run_root.is_empty() {
                    state.runs.end(&run_root, &run_scope, &cancel);
                }
                return assistant_error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "assistant is not configured — open AI setup in the browser and save a URL, \
                     model and key, or point FNSCOPE_LLM_BASE_URL at a local model"
                        .to_owned(),
                );
            };
            let turn = agent::run::TurnInput {
                store: Arc::clone(store),
                session_id: archived.session_id.clone(),
                assistant_seq: archived.assistant_seq,
                scan_root: scope.scan_root.clone(),
                terminal: Arc::clone(&state.terminal),
                backend: Arc::clone(backend),
                system: system.clone(),
                history: history.clone(),
                context: agent_context,
                question: question.clone(),
                image: image.clone(),
                mode: mode.to_owned(),
                access: access.to_owned(),
                allowed_tools: Vec::new(),
                read_only: false,
                // The same effective value the guidance and OpenCode runtime see,
                // so a saved `code` selection reaches the built-in registry.
                tool_mode: state.opencode.tool_mode(),
                cancel: cancel.clone(),
                rescan: Some(Arc::clone(&state.rescan)),
                project_scope_id: scope.id.clone(),
            };
            let ui_bridge = state.ui_bridge();
            let ran =
                tokio::task::spawn_blocking(move || agent::run::run_turn_with_ui(turn, ui_bridge))
                    .await;
            // Retire the entry before replying, so a delete that observes the
            // response never waits on a turn that has already sealed.
            if !run_root.is_empty() {
                state.runs.end(&run_root, &run_scope, &cancel);
            }
            return match ran {
                Ok(Ok(result)) => {
                    finish_turn_status(&lease, &result.status);
                    let turn_id = lease.id().to_owned();
                    drop(lease);
                    if result.reason == "final" {
                        spawn_wake_watchers_after_final(state, &scope, &result.answer);
                    }
                    Json(assistant::AssistantResponse {
                        ok: true,
                        turn_id: Some(turn_id),
                        answer: Some(result.answer),
                        error: None,
                        context: Some(summary),
                        session_id: Some(archived.session_id.clone()),
                        user_seq: Some(archived.user_seq),
                        assistant_seq: Some(archived.assistant_seq),
                        assistant_status: Some(result.status),
                        wrote: result.wrote,
                        model: result.model,
                        usage: result.usage,
                        duration_ms: Some(result.duration_ms),
                    })
                    .into_response()
                }
                Ok(Err(error)) => assistant_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("agent loop failed: {error}"),
                ),
                Err(error) => assistant_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("agent task failed: {error}"),
                ),
            };
        }
    }

    let Some(backend) = backend else {
        return assistant_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "assistant is not configured — open AI setup in the browser and save a URL, \
             model and key, or point FNSCOPE_LLM_BASE_URL at a local model"
                .to_owned(),
        );
    };
    let memory_backend = Arc::clone(&backend);
    let answer_backend = Arc::clone(&backend);
    let answered = tokio::task::spawn_blocking({
        let system = system.clone();
        let history = history.clone();
        let prompt = prompt.clone();
        let image = image.clone();
        move || answer_backend.answer(&system, &history, &prompt, image.as_deref())
    })
    .await;

    let (answer, status, failure) = match answered {
        Ok(Ok(answer)) => (Some(answer), "complete", None),
        Ok(Err(message)) => (
            None,
            "interrupted",
            Some((StatusCode::BAD_GATEWAY, message)),
        ),
        Err(error) => (
            None,
            "interrupted",
            Some((
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("assistant task failed: {error}"),
            )),
        ),
    };

    let succeeded = failure.is_none();
    if let Some(archived) = archived.as_ref() {
        if let Some(store) = store.as_ref() {
            let session_id = archived.session_id.clone();
            let seq = archived.assistant_seq;
            let status_owned = status.to_owned();
            let content = answer.clone();
            let store_for_update = Arc::clone(store);
            let updated = tokio::task::spawn_blocking(move || {
                store_for_update.update_assistant_message(
                    &session_id,
                    seq,
                    &status_owned,
                    content.as_deref(),
                    None,
                )
            })
            .await;
            // A failed archive write on a successful answer must be visible, not silent.
            if succeeded && !matches!(updated, Ok(Ok(()))) {
                return assistant_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "the answer could not be written to the session archive".to_owned(),
                );
            }
            if succeeded {
                let store_for_culture = Arc::clone(store);
                let session_for_culture = archived.session_id.clone();
                let previous_culture = archived.session.culture_notes.clone();
                let compaction_mode = archived.session.compaction_mode.clone();
                let culture_result =
                    tokio::task::spawn_blocking(move || -> anyhow::Result<String> {
                        let messages = store_for_culture
                            .list_assistant_messages(&session_for_culture, MAX_SESSION_MESSAGES)?;
                        let culture =
                            assistant_memory::update_culture(&previous_culture, &messages);
                        store_for_culture.set_assistant_culture(&session_for_culture, &culture)?;
                        Ok(culture)
                    })
                    .await;
                match culture_result {
                    Ok(Ok(culture)) => {
                        // LLM compaction is optional and detached: it never delays an answer.
                        if compaction_mode == "llm"
                            && assistant_memory::estimate_tokens(&culture)
                                > assistant_memory::CULTURE_TOKEN_CAP
                        {
                            let store_for_summary = Arc::clone(store);
                            let backend_for_summary = Arc::clone(&memory_backend);
                            let session_for_summary = archived.session_id.clone();
                            tokio::task::spawn_blocking(move || {
                                let compacted = assistant_memory::compact_culture(
                                    backend_for_summary.as_ref(),
                                    "llm",
                                    &culture,
                                );
                                let _ = store_for_summary
                                    .set_assistant_culture(&session_for_summary, &compacted);
                            });
                        }
                    }
                    Ok(Err(error)) => {
                        return assistant_error_archived(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            format!("could not update session memory: {error}"),
                            Some(archived),
                            status,
                        )
                    }
                    Err(error) => {
                        return assistant_error_archived(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            format!("session memory task failed: {error}"),
                            Some(archived),
                            status,
                        )
                    }
                }
            }
        }
    }

    if let Some((status_code, message)) = failure {
        finish_turn_status(&lease, status);
        return assistant_error_archived(status_code, message, archived.as_ref(), status);
    }

    let (session_id, user_seq, assistant_seq, assistant_status) = match archived.as_ref() {
        Some(archived) => (
            Some(archived.session_id.clone()),
            Some(archived.user_seq),
            Some(archived.assistant_seq),
            Some(status.to_owned()),
        ),
        None => (None, None, None, None),
    };
    finish_turn_status(&lease, status);
    let turn_id = lease.id().to_owned();
    drop(lease);
    // The plain answer path is a clean final turn too; wake watchers after
    // releasing this conversation so a slow watcher cannot block the next ask.
    if let Some(answer) = answer.as_deref() {
        spawn_wake_watchers_after_final(state, &scope, answer);
    }
    Json(assistant::AssistantResponse {
        ok: true,
        turn_id: Some(turn_id),
        answer,
        error: None,
        context: Some(summary),
        session_id,
        user_seq,
        assistant_seq,
        assistant_status,
        wrote: false,
        model: None,
        usage: None,
        duration_ms: None,
    })
    .into_response()
}

/// Maps an engine message status onto the durable turn lifecycle.
fn finish_turn_status(lease: &agent::turns::TurnLease, status: &str) {
    let terminal = match status {
        "complete" | "completed" => "completed",
        "failed" => "failed",
        _ => "interrupted",
    };
    lease.finish(terminal, None);
}

/// One ask's persisted identity so the response can echo its `m<N>` refs.
struct ArchivedAsk {
    /// Session that owns both turns.
    session_id: String,
    /// Seq of the user turn.
    user_seq: i64,
    /// Seq of the streaming assistant placeholder.
    assistant_seq: i64,
    /// Session settings and culture loaded before the model call.
    session: fnscope_store::AssistantSession,
    /// Archive snapshot including the user turn and the streaming placeholder.
    messages: Vec<fnscope_store::AssistantMessage>,
}

/// Builds the cache-ordered layers for an archived ask, with recalled turns in their slot.
///
/// `question` is the full prompt tail (hidden focus and context plus the typed text);
/// `hint_question` is the typed text alone, so Memory Hints scan what the user asked
/// rather than the serialized context header.
#[allow(clippy::too_many_arguments)]
fn build_archived_layers(
    archived: &ArchivedAsk,
    context: &str,
    question: &str,
    hint_question: &str,
    terminal_digest: Option<&str>,
    active_ids: &[String],
    file_paths: &[String],
    recall: &[fnscope_store::AssistantMessage],
) -> (String, Vec<assistant::AssistantMessage>, String) {
    let session = &archived.session;
    let ceiling = session.token_ceiling.max(1) as usize;
    // First pass finds the exact hot-window boundary without hints.
    let probe = assistant_memory::build_layers(
        session,
        &archived.messages,
        &session.culture_notes,
        &[],
        context,
        &[],
        terminal_digest,
        question,
        archived.user_seq,
        ceiling,
    );
    let hints = assistant_memory::scan_memory_hints(
        &archived.messages,
        probe.stats.hot_window_start,
        hint_question,
        active_ids,
        file_paths,
        assistant_memory::MAX_HINTS,
    );
    let layers = assistant_memory::build_layers(
        session,
        &archived.messages,
        &session.culture_notes,
        recall,
        context,
        &hints,
        terminal_digest,
        question,
        archived.user_seq,
        ceiling,
    );
    (layers.system, layers.history, layers.prompt)
}

/// Trims browser history for the stateless path; the archive path uses `build_layers`.
fn legacy_history(history: &[assistant::AssistantMessage]) -> Vec<assistant::AssistantMessage> {
    history
        .iter()
        .rev()
        .take(assistant::MAX_HISTORY)
        .rev()
        .map(|message| assistant::AssistantMessage {
            role: message.role.clone(),
            content: message.content.chars().take(4_000).collect(),
        })
        .collect()
}

/// Trims and bounds an optional non-human author stamp (`watcher:<id>`).
fn normalize_assistant_origin(raw: Option<&str>) -> Option<String> {
    let text = raw?.trim();
    if text.is_empty() {
        return None;
    }
    Some(clip_text(text, 80))
}

/// Session key for one scope: delegates to the session module's identity seam.
pub(crate) fn session_scope_key(scope: &ScopeConfig) -> String {
    session::session_scope_key(scope)
}

/// Bounds a stored excerpt without splitting a UTF-8 character.
fn clip_text(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    text.chars()
        .take(limit.saturating_sub(1))
        .collect::<String>()
        + "…"
}

/// Persists the user turn and the streaming placeholder before the model call.
#[allow(clippy::too_many_arguments)]
fn persist_ask_start(
    store: &fnscope_store::Store,
    scope_key: &str,
    token_ceiling: i64,
    compaction_mode: &str,
    history: &[(String, String)],
    question: &str,
    reply_to_seq: Option<i64>,
    reply_snippet: Option<&str>,
    origin: Option<&str>,
) -> anyhow::Result<ArchivedAsk> {
    let session = store.get_or_create_assistant_session_with_defaults(
        scope_key,
        token_ceiling,
        compaction_mode,
    )?;
    // Seed the browser's in-memory turns exactly once, when the archive is empty.
    if store.list_assistant_messages(&session.id, 1)?.is_empty() {
        for (role, content) in history {
            if content.trim().is_empty() {
                continue;
            }
            let role = if role == "assistant" {
                "assistant"
            } else {
                "user"
            };
            store.append_assistant_message(&session.id, role, content, "complete", None, None)?;
        }
    }
    let user =
        store.append_assistant_message(&session.id, "user", question, "complete", None, None)?;
    if reply_to_seq.is_some() || reply_snippet.is_some() {
        store.set_assistant_reply(&session.id, user.seq, reply_to_seq, reply_snippet)?;
    }
    let assistant = store.append_assistant_message(
        &session.id,
        "assistant",
        "",
        "streaming",
        None,
        Some(&user.id),
    )?;
    if let Some(origin) = origin {
        // Stamp both halves of the turn so the archive and UI can mark it as
        // watcher-authored even after a reload.
        store.set_assistant_origin(&session.id, user.seq, Some(origin))?;
        store.set_assistant_origin(&session.id, assistant.seq, Some(origin))?;
    }
    // One navigable tree row per project: the orchestrator row follows the newest
    // turn's scope, so the drawer can always open the live session.
    let now = chrono::Utc::now().to_rfc3339();
    store.register_agent_session(&fnscope_store::AgentSession {
        id: String::new(),
        project_scope_id: session.scope_id.clone(),
        session_kind: "main".to_owned(),
        parent_session_id: None,
        parent_action_id: None,
        owner_key: Some("main".to_owned()),
        engine_id: String::new(),
        external_session_id: None,
        event_scope_id: format!("s{}", assistant.seq),
        label: "Orchestrator".to_owned(),
        interaction_mode: "interactive".to_owned(),
        model: None,
        thinking: None,
        status: "idle".to_owned(),
        created_at: now.clone(),
        updated_at: now,
    })?;
    let session_id = session.id.clone();
    let messages = store.list_assistant_messages(&session_id, MAX_SESSION_MESSAGES)?;
    Ok(ArchivedAsk {
        session_id,
        user_seq: user.seq,
        assistant_seq: assistant.seq,
        session,
        messages,
    })
}

/// Query for the global session route; `scopeId` is the canonical project root.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AssistantSessionQuery {
    /// Scope selector; required.
    #[serde(default)]
    scope_id: String,
}

/// Resolves the canonical root (or registry id) named by the session query.
fn find_session_scope(state: &AppState, requested: &str) -> Option<ScopeConfig> {
    state
        .registry
        .scopes()
        .into_iter()
        .find(|scope| scope.project_root.as_deref() == Some(requested) || scope.id == requested)
}

/// GET /api/assistant/session — hydrates the drawer from the archive.
async fn assistant_session(
    State(state): State<Arc<AppState>>,
    Query(query): Query<AssistantSessionQuery>,
) -> Response {
    let requested = query.scope_id.trim();
    if requested.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "scopeId is required".to_owned());
    }
    let Some(scope) = find_session_scope(&state, requested) else {
        return unknown_scope(requested);
    };
    session::session_response(&state, &scope, false).await
}

/// POST /api/assistant/session/reset — Clear Working Focus for one scope.
async fn assistant_session_reset(
    State(state): State<Arc<AppState>>,
    Query(query): Query<AssistantSessionQuery>,
) -> Response {
    let requested = query.scope_id.trim();
    if requested.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "scopeId is required".to_owned());
    }
    let Some(scope) = find_session_scope(&state, requested) else {
        return unknown_scope(requested);
    };
    session::session_response(&state, &scope, true).await
}

/// GET /api/scopes/{id}/assistant/session — alias using the registry id.
async fn scoped_assistant_session(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    session::session_response(&state, &scope, false).await
}

/// Query for the per-scope event projection.
#[derive(Deserialize)]
struct ScopeEventsQuery {
    /// Return events with a seq greater than this; 0 returns all.
    #[serde(default)]
    after: i64,
}

/// GET /api/scopes/{id}/assistant/scopes/{scope_id}/events - live or projected rows.
async fn scoped_agent_scope_events(
    State(state): State<Arc<AppState>>,
    AxumPath((id, scope_id)): AxumPath<(String, String)>,
    Query(query): Query<ScopeEventsQuery>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let scope_id = scope_id.trim().to_owned();
    if scope_id.len() > 80 || !scope_id.starts_with('s') || scope_id.contains('/') {
        return error_response(StatusCode::BAD_REQUEST, "invalid scope id".to_owned());
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return unknown_scope(&id);
    };
    let key = session_scope_key(&scope);
    let after = query.after.max(0);
    let loaded = tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
        let Some(session) = store.get_assistant_session(&key)? else {
            return Ok(agent::store::ScopeEventsResponse {
                scope_id,
                turn_id: None,
                projected: false,
                events: Vec::new(),
                scope: None,
            });
        };
        let mut payload = agent::store::load_scope_events(&store, &session.id, &scope_id, after)?;
        if let Ok(Some(turn)) = store.turn_for_scope(&session.id, &scope_id) {
            payload.turn_id = Some(turn.id);
        }
        Ok(payload)
    })
    .await;
    match loaded {
        Ok(Ok(payload)) => Json(payload).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not load scope events: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("scope event task failed: {error}"),
        ),
    }
}

/// One session row as the browser consumes it.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct AgentSessionView {
    id: String,
    project_scope_id: String,
    session_kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_action_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    owner_key: Option<String>,
    engine_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    external_session_id: Option<String>,
    event_scope_id: String,
    label: String,
    interaction_mode: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    thinking: Option<String>,
    status: String,
    created_at: String,
    updated_at: String,
}

impl From<fnscope_store::AgentSession> for AgentSessionView {
    fn from(session: fnscope_store::AgentSession) -> Self {
        Self {
            id: session.id,
            project_scope_id: session.project_scope_id,
            session_kind: session.session_kind,
            parent_session_id: session.parent_session_id,
            parent_action_id: session.parent_action_id,
            owner_key: session.owner_key,
            engine_id: session.engine_id,
            external_session_id: session.external_session_id,
            event_scope_id: session.event_scope_id,
            label: session.label,
            interaction_mode: session.interaction_mode,
            model: session.model,
            thinking: session.thinking,
            status: session.status,
            created_at: session.created_at,
            updated_at: session.updated_at,
        }
    }
}

/// GET /api/scopes/{id}/sessions - the project's session tree.
async fn scoped_agent_sessions(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return Json(json!({ "sessions": [] })).into_response();
    };
    let project_scope = scope.id.clone();
    let listed =
        tokio::task::spawn_blocking(move || store.list_agent_sessions(&project_scope)).await;
    match listed {
        Ok(Ok(sessions)) => {
            let sessions: Vec<AgentSessionView> =
                sessions.into_iter().map(AgentSessionView::from).collect();
            Json(json!({ "sessions": sessions })).into_response()
        }
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not list sessions: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("session list task failed: {error}"),
        ),
    }
}

/// Query for one session's event projection.
#[derive(Deserialize)]
struct SessionEventsQuery {
    /// Return events with a seq greater than this; 0 returns all.
    #[serde(default)]
    after: i64,
    /// Optional archived Execution Scope id (`s2`); defaults to the session's latest.
    #[serde(default, rename = "scopeId", alias = "scope_id")]
    scope_id: Option<String>,
}

/// GET /api/scopes/{id}/sessions/{session_id}/events - one session's event rows.
///
/// The optional `scopeId` query picks an earlier archived turn scope in the same
/// owner session so the watcher transcript can attach every turn's real trace.
async fn scoped_agent_session_events(
    State(state): State<Arc<AppState>>,
    AxumPath((id, session_id)): AxumPath<(String, String)>,
    Query(query): Query<SessionEventsQuery>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return unknown_scope(&id);
    };
    let requested_scope = match query.scope_id {
        Some(raw) => {
            let candidate = raw.trim().to_owned();
            if candidate.len() > 80 || !candidate.starts_with('s') || candidate.contains('/') {
                return error_response(StatusCode::BAD_REQUEST, "invalid scope id".to_owned());
            }
            Some(candidate)
        }
        None => None,
    };
    let key = session_scope_key(&scope);
    let project_scope = scope.id.clone();
    let session_id = session_id.trim().to_owned();
    let after = query.after.max(0);
    let loaded = tokio::task::spawn_blocking(
        move || -> anyhow::Result<agent::store::ScopeEventsResponse> {
            let Some(target) = store.get_agent_session(&project_scope, &session_id)? else {
                anyhow::bail!("unknown session: {session_id}");
            };
            // Each owner has its own assistant conversation; main, watcher and subagent
            // events must resolve against the owner session, not always the main one.
            let owner = target.owner_key.as_deref().unwrap_or("main");
            let session = if owner == "main" {
                store.get_assistant_session(&key)?
            } else {
                store.get_assistant_session_for_owner(&key, owner)?
            };
            let Some(session) = session else {
                anyhow::bail!("no assistant session for owner: {owner}");
            };
            let scope_id = requested_scope
                .as_deref()
                .unwrap_or(&target.event_scope_id)
                .to_owned();
            let mut payload =
                agent::store::load_scope_events(&store, &session.id, &scope_id, after)?;
            if let Ok(Some(turn)) = store.turn_for_scope(&session.id, &scope_id) {
                payload.turn_id = Some(turn.id);
            }
            Ok(payload)
        },
    )
    .await;
    match loaded {
        Ok(Ok(payload)) => Json(payload).into_response(),
        Ok(Err(error)) => error_response(StatusCode::NOT_FOUND, error.to_string()),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("session event task failed: {error}"),
        ),
    }
}

/// GET /api/scopes/{id}/assistant/scopes/{scope_id}/trace - persisted agent diagnostics.
async fn scoped_agent_scope_trace(
    State(state): State<Arc<AppState>>,
    AxumPath((id, scope_id)): AxumPath<(String, String)>,
    Query(query): Query<ScopeEventsQuery>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let scope_id = scope_id.trim().to_owned();
    if scope_id.len() > 80 || !scope_id.starts_with('s') || scope_id.contains('/') {
        return error_response(StatusCode::BAD_REQUEST, "invalid scope id".to_owned());
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return unknown_scope(&id);
    };
    let key = session_scope_key(&scope);
    let after = query.after.max(0);
    let loaded = tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
        let Some(session) = store.get_assistant_session(&key)? else {
            return Ok(agent::trace::ScopeTraceResponse {
                scope_id,
                entries: Vec::new(),
            });
        };
        agent::trace::load_scope_trace(&store, &session.id, &scope_id, after)
    })
    .await;
    match loaded {
        Ok(Ok(payload)) => Json(payload).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not load scope trace: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("scope trace task failed: {error}"),
        ),
    }
}

/// Optional scope filter for the live agent stream.
#[derive(Deserialize)]
struct AgentStreamQuery {
    #[serde(rename = "scopeId", default)]
    scope_id: Option<String>,
}

/// GET /api/scopes/{id}/assistant/stream - live persisted agent events.
async fn scoped_agent_stream(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<AgentStreamQuery>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return unknown_scope(&id);
    };
    let session_id = match store.get_or_create_assistant_session(&session_scope_key(&scope)) {
        Ok(session) => session.id,
        Err(error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("could not resolve the stream session: {error}"),
            )
        }
    };
    let filter = query.scope_id.map(|value| value.trim().to_owned());
    let receiver = agent::stream::subscribe();
    // The guard lives inside the stream closure: it counts only for this
    // assistant session while the response is actually open, so approval
    // prompts know whether a UI attached to this session can answer them.
    let client = agent::stream::attach_sse_client(&session_id);
    let stream = BroadcastStream::new(receiver).filter_map(move |item| {
        let _attached = &client;
        match item {
            Ok(event) => {
                // Frames are namespaced by assistant session: two projects reusing `s2`
                // must never see each other's scopes or approvals.
                if event.session_id != session_id {
                    return None;
                }
                if let Some(filter) = filter.as_deref() {
                    if event.scope_id != filter {
                        return None;
                    }
                }
                let data = serde_json::to_string(&event).ok()?;
                Some(Ok::<Event, Infallible>(
                    Event::default().event("agent").data(data),
                ))
            }
            Err(BroadcastStreamRecvError::Lagged(missed)) => Some(Ok::<Event, Infallible>(
                Event::default()
                    .event("gap")
                    .data(json!({ "missed": missed }).to_string()),
            )),
        }
    });
    Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response()
}

/// GET /api/scopes/{id}/events - live graph revision events for one scope.
async fn scoped_graph_events(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let receiver = state.rescan.subscribe(&scope.id);
    let stream = BroadcastStream::new(receiver).filter_map(|item| match item {
        Ok(event) => {
            let data = serde_json::to_string(&event).ok()?;
            Some(Ok::<Event, Infallible>(
                Event::default().event("graph").data(data),
            ))
        }
        // The change list is re-hydrated by the client, so a lagged frame is safe to drop.
        Err(BroadcastStreamRecvError::Lagged(_)) => None,
    });
    Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response()
}

/// Query for the change ledger feed.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProjectChangesQuery {
    /// Only rows not yet marked reviewed.
    #[serde(default)]
    unreviewed: bool,
    /// Newest events to return; clamped by the store.
    #[serde(default)]
    limit: Option<usize>,
}

/// One change event as the browser consumes it.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ChangeEventView {
    id: String,
    project_id: String,
    revision: i64,
    source: String,
    changed_paths: Vec<String>,
    added_count: i64,
    modified_count: i64,
    removed_count: i64,
    moved_count: i64,
    formatted_count: i64,
    created_at: String,
}

/// One changed function as the browser consumes it.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct FunctionChangeView {
    id: String,
    event_id: String,
    revision: i64,
    function_id: String,
    function_name: String,
    file_path: String,
    change_kind: String,
    added_lines: i64,
    removed_lines: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    diff_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    prev_ast_hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_ast_hash: Option<String>,
    changed_step_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reviewed_at: Option<String>,
    created_at: String,
}

/// Parses a stored JSON string array, treating malformed data as empty.
fn stored_string_list(raw: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(raw).unwrap_or_default()
}

/// The inserted step ids stored by the store's step LCS.
fn stored_added_steps(raw: Option<&str>) -> Vec<String> {
    raw.and_then(|json| serde_json::from_str::<Value>(json).ok())
        .and_then(|value| value.get("added").cloned())
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default()
}

/// GET /api/scopes/{id}/changes - recent or unreviewed ledger rows.
async fn scoped_project_changes(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<ProjectChangesQuery>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return unknown_scope(&id);
    };
    let Some(root) = scope.project_root.clone() else {
        return Json(json!({ "events": [], "changes": [] })).into_response();
    };
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let loaded = tokio::task::spawn_blocking(move || {
        store.list_project_changes(Path::new(&root), query.unreviewed, limit)
    })
    .await;
    match loaded {
        Ok(Ok((events, changes))) => {
            let events: Vec<ChangeEventView> = events
                .into_iter()
                .map(|event| ChangeEventView {
                    id: event.id,
                    project_id: event.project_id,
                    revision: event.revision,
                    source: event.source,
                    changed_paths: stored_string_list(&event.changed_paths_json),
                    added_count: event.added_count,
                    modified_count: event.modified_count,
                    removed_count: event.removed_count,
                    moved_count: event.moved_count,
                    formatted_count: event.formatted_count,
                    created_at: event.created_at,
                })
                .collect();
            let changes: Vec<FunctionChangeView> = changes
                .into_iter()
                .map(|change| FunctionChangeView {
                    id: change.id,
                    event_id: change.event_id,
                    revision: change.revision,
                    function_id: change.function_id,
                    function_name: change.function_name,
                    file_path: change.file_path,
                    change_kind: change.change_kind,
                    added_lines: change.added_lines,
                    removed_lines: change.removed_lines,
                    diff_text: change.diff_text,
                    prev_ast_hash: change.prev_ast_hash,
                    next_ast_hash: change.next_ast_hash,
                    changed_step_ids: stored_added_steps(change.changed_step_ids_json.as_deref()),
                    reviewed_at: change.reviewed_at,
                    created_at: change.created_at,
                })
                .collect();
            Json(json!({ "events": events, "changes": changes })).into_response()
        }
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not read the change ledger: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("change ledger task failed: {error}"),
        ),
    }
}

/// Body of the review route.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReviewChangesRequest {
    /// Specific function ids to mark reviewed.
    #[serde(default)]
    function_ids: Vec<String>,
    /// Marks every unreviewed change of the project.
    #[serde(default)]
    all: bool,
}

/// POST /api/scopes/{id}/changes/review - acknowledge ledger rows.
async fn scoped_review_changes(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<ReviewChangesRequest>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return unknown_scope(&id);
    };
    if !body.all && body.function_ids.is_empty() {
        return error_response(
            StatusCode::BAD_REQUEST,
            "functionIds or all is required".to_owned(),
        );
    }
    let Some(root) = scope.project_root.clone() else {
        return Json(json!({ "reviewed": 0 })).into_response();
    };
    let targets = if body.all {
        None
    } else {
        Some(body.function_ids)
    };
    let reviewed = tokio::task::spawn_blocking(move || {
        store.mark_project_changes_reviewed(Path::new(&root), targets.as_deref())
    })
    .await;
    match reviewed {
        Ok(Ok(count)) => Json(json!({ "reviewed": count })).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not review the changes: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("review task failed: {error}"),
        ),
    }
}

/// GET /api/watchers - every watcher profile.
async fn watcher_profiles(State(state): State<Arc<AppState>>) -> Response {
    let Some(store) = state.registry.store() else {
        return Json(json!({ "watchers": [] })).into_response();
    };
    match tokio::task::spawn_blocking(move || store.list_watcher_profiles()).await {
        Ok(Ok(profiles)) => {
            let watchers: Vec<Value> = profiles.iter().map(watchers::profile_view).collect();
            Json(json!({ "watchers": watchers })).into_response()
        }
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not list watchers: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("watcher list task failed: {error}"),
        ),
    }
}

/// Keeps a watcher mode inside the documented set.
fn watcher_mode(value: Option<&str>) -> Result<String, String> {
    match value.map(str::trim).unwrap_or("") {
        "" | "nudge" => Ok("nudge".to_owned()),
        "auto_continue" => Ok("auto_continue".to_owned()),
        "audit_only" => Ok("audit_only".to_owned()),
        other => Err(format!("unknown watcher mode: {other}")),
    }
}

/// POST /api/watchers - create one watcher profile.
async fn watcher_profile_create(
    State(state): State<Arc<AppState>>,
    Json(body): Json<watchers::WatcherProfileBody>,
) -> Response {
    let Some(store) = state.registry.store() else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    let name = body.name.as_deref().map(str::trim).unwrap_or("");
    if name.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "name is required".to_owned());
    }
    let mode = match watcher_mode(body.mode.as_deref()) {
        Ok(mode) => mode,
        Err(message) => return error_response(StatusCode::BAD_REQUEST, message),
    };
    let now = chrono::Utc::now().to_rfc3339();
    let profile = fnscope_store::WatcherProfile {
        id: String::new(),
        name: name.to_owned(),
        enabled: true,
        engine_id: body.engine_id.unwrap_or_default().trim().to_owned(),
        model: body.model.filter(|value| !value.trim().is_empty()),
        thinking: body.thinking.filter(|value| !value.trim().is_empty()),
        instructions: body.instructions.unwrap_or_default(),
        allowed_tools_json: watchers::tools_json(body.allowed_tools.as_deref()),
        mode,
        countdown_seconds: body.countdown_seconds.unwrap_or(20).clamp(5, 3600),
        presence_aware: body.presence_aware.unwrap_or(true),
        max_consecutive_turns: body.max_consecutive_turns.unwrap_or(5).clamp(1, 50),
        session_policy: "persistent".to_owned(),
        created_at: now.clone(),
        updated_at: now,
    };
    match tokio::task::spawn_blocking(move || store.create_watcher_profile(&profile)).await {
        Ok(Ok(stored)) => Json(watchers::profile_view(&stored)).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not create the watcher: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("watcher create task failed: {error}"),
        ),
    }
}

/// PUT /api/watchers/{id} - update one watcher profile.
async fn watcher_profile_update(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<watchers::WatcherProfileBody>,
) -> Response {
    let Some(store) = state.registry.store() else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    let mode = match watcher_mode(body.mode.as_deref()) {
        Ok(mode) => mode,
        Err(message) => return error_response(StatusCode::BAD_REQUEST, message),
    };
    let name = body.name.as_deref().map(str::trim).map(str::to_owned);
    let engine = body.engine_id.as_deref().map(str::trim).map(str::to_owned);
    // A present-but-empty override is explicit: the store clears it back to
    // the assistant model. Absent stays absent so partial updates keep it.
    let model = body.model.map(|value| value.trim().to_owned());
    let thinking = body.thinking.map(|value| value.trim().to_owned());
    let instructions = body.instructions;
    let tools = body
        .allowed_tools
        .as_deref()
        .map(|tools| watchers::tools_json(Some(tools)));
    let countdown = body.countdown_seconds.map(|value| value.clamp(5, 3600));
    let max_turns = body.max_consecutive_turns.map(|value| value.clamp(1, 50));
    let presence_aware = body.presence_aware;
    let updated = tokio::task::spawn_blocking(move || {
        store.update_watcher_profile(
            &id,
            name.as_deref(),
            None,
            engine.as_deref(),
            model.as_deref(),
            thinking.as_deref(),
            instructions.as_deref(),
            tools.as_deref(),
            Some(&mode),
            countdown,
            presence_aware,
            max_turns,
        )
    })
    .await;
    match updated {
        Ok(Ok(())) => Json(json!({ "ok": true })).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not update the watcher: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("watcher update task failed: {error}"),
        ),
    }
}

/// DELETE /api/watchers/{id} - remove one watcher profile.
async fn watcher_profile_delete(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let Some(store) = state.registry.store() else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    match tokio::task::spawn_blocking(move || store.delete_watcher_profile(&id)).await {
        Ok(Ok(())) => Json(json!({ "ok": true })).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not delete the watcher: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("watcher delete task failed: {error}"),
        ),
    }
}

/// GET /api/scopes/{id}/watchers - profiles joined with this project's state.
async fn scoped_watchers(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return Json(json!({ "watchers": [] })).into_response();
    };
    let presence_key = scope.id.clone();
    let project_scope = scope.id.clone();
    let listed = tokio::task::spawn_blocking(move || -> anyhow::Result<Vec<Value>> {
        let profiles = store.list_watcher_profiles()?;
        let states = store.list_watcher_scope_states(&project_scope)?;
        Ok(profiles
            .iter()
            .map(|profile| {
                let state = states.iter().find(|state| state.watcher_id == profile.id);
                watchers::scope_watcher_view(profile, state)
            })
            .collect())
    })
    .await;
    match listed {
        Ok(Ok(mut rows)) => {
            let (countdowns, stops) = state.watcher_presence.snapshot(&presence_key);
            for row in &mut rows {
                let Some(id) = row
                    .get("profile")
                    .and_then(|profile| profile.get("id"))
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                else {
                    continue;
                };
                if let Some(countdown) = countdowns.get(&id) {
                    row["countdown"] = json!(countdown);
                }
                if let Some(stop) = stops.get(&id) {
                    row["stop"] = json!(stop);
                }
            }
            Json(json!({ "watchers": rows })).into_response()
        }
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not list project watchers: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("watcher scope task failed: {error}"),
        ),
    }
}

/// Body of the enable route.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WatcherEnableBody {
    /// Whether this watcher runs on this project.
    #[serde(default)]
    enabled: bool,
}

/// POST /api/scopes/{id}/watchers/{watcher_id}/enable - per-project switch.
async fn scoped_watcher_enable(
    State(state): State<Arc<AppState>>,
    AxumPath((id, watcher_id)): AxumPath<(String, String)>,
    Json(body): Json<WatcherEnableBody>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return unknown_scope(&id);
    };
    let project_scope = scope.id.clone();
    let enabled = body.enabled;
    if !enabled && state.watcher_presence.cancel(&scope.id, &watcher_id) {
        state.watcher_presence.record_stop(
            &scope.id,
            &watcher_id,
            "disabled",
            "Auto-continue stopped: the watcher was disabled for this project.",
        );
    }
    match tokio::task::spawn_blocking(move || {
        store.set_watcher_scope_enabled(&project_scope, &watcher_id, enabled)
    })
    .await
    {
        Ok(Ok(())) => Json(json!({ "ok": true, "enabled": enabled })).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not toggle the watcher: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("watcher toggle task failed: {error}"),
        ),
    }
}

/// Effective engine and labels for one watcher wake.
struct WatcherBackend {
    /// Adapter that executes the bounded read-only turn.
    engine: watchers::WatcherEngine,
    /// Model label recorded on the watcher session row.
    model: Option<String>,
    /// Thinking label recorded on the watcher session row.
    thinking: Option<String>,
    /// Token ceiling copied into a new watcher session.
    token_ceiling: i64,
    /// Compaction mode copied into a new watcher session.
    compaction_mode: String,
}

/// Why one watcher profile cannot take a safe wake turn right now.
enum WatcherWakeBlock {
    /// Requested engine is not usable for read-only watcher turns.
    Engine {
        /// Engine id requested by the profile or active preference.
        engine: String,
        /// Human-readable reason the engine is refused.
        reason: String,
    },
    /// No Built-in backend is configured for the resolved model/settings.
    Model,
}

/// Resolves the profile's effective engine and backend, failing closed.
///
/// Built-in, isolated OpenCode sidecars and external NDJSON adapters that declare
/// `capabilities.readOnly` are allowed; missing binaries, manifests or backends fail
/// closed before any model turn runs.
fn resolve_watcher_backend(
    state: &AppState,
    profile: &fnscope_store::WatcherProfile,
) -> Result<WatcherBackend, WatcherWakeBlock> {
    let requested = profile.engine_id.trim();
    let engine = if requested.is_empty() {
        state.engines.active_id()
    } else {
        requested.to_owned()
    };
    let ai = state
        .ai
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let override_model = profile
        .model
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let override_thinking = profile
        .thinking
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let model = override_model
        .map(str::to_owned)
        .unwrap_or_else(|| ai.settings.model.clone());
    let thinking = override_thinking
        .map(str::to_owned)
        .unwrap_or_else(|| ai.settings.thinking.clone());
    let token_ceiling = ai.settings.token_ceiling;
    let compaction_mode = ai.settings.compaction_mode.clone();
    if engine == "opencode" {
        if !state.opencode.binary_available() {
            return Err(WatcherWakeBlock::Engine {
                engine,
                reason: "the OpenCode binary is not available.".to_owned(),
            });
        }
        let provider = Some(agent::opencode::OpencodeProvider {
            base_url: ai.settings.base_url.clone(),
            model: model.clone(),
            model_source: ai.settings.model_source.clone(),
            api_key: ai.settings.request_key(),
        });
        return Ok(WatcherBackend {
            engine: watchers::WatcherEngine::Opencode {
                manager: Arc::clone(&state.opencode),
                provider,
                thinking: (!thinking.trim().is_empty()).then_some(thinking),
            },
            model: override_model.map(str::to_owned).or_else(|| {
                (!ai.settings.model.trim().is_empty()).then(|| ai.settings.model.clone())
            }),
            thinking: override_thinking.map(str::to_owned).or_else(|| {
                (!ai.settings.thinking.trim().is_empty()).then(|| ai.settings.thinking.clone())
            }),
            token_ceiling,
            compaction_mode,
        });
    }
    if engine != "builtin" {
        let Some(adapter) = state.engines.external(&engine) else {
            return Err(WatcherWakeBlock::Engine {
                engine,
                reason: "the adapter is not registered.".to_owned(),
            });
        };
        if adapter.resolved.is_none() {
            return Err(WatcherWakeBlock::Engine {
                engine,
                reason: "the adapter command is not available.".to_owned(),
            });
        }
        if !adapter.manifest.capabilities.read_only {
            return Err(WatcherWakeBlock::Engine {
                engine,
                reason: "the adapter did not declare the readOnly capability, so it is refused."
                    .to_owned(),
            });
        }
        return Ok(WatcherBackend {
            engine: watchers::WatcherEngine::External {
                registry: Arc::clone(&state.engines),
                engine_id: engine,
            },
            model: override_model.map(str::to_owned).or_else(|| {
                (!ai.settings.model.trim().is_empty()).then(|| ai.settings.model.clone())
            }),
            thinking: (!thinking.trim().is_empty()).then_some(thinking),
            token_ceiling,
            compaction_mode,
        });
    }
    let backend: Option<Arc<dyn assistant::AssistantBackend>> =
        if override_model.is_none() && override_thinking.is_none() {
            ai.backend.clone()
        } else {
            assistant::OpenAiAssistant::from_provider(
                &ai.settings.base_url,
                &model,
                ai.settings.api_key.as_deref(),
            )
            .map(|backend| backend.with_thinking(&thinking))
            .map(|backend| Arc::new(backend) as Arc<dyn assistant::AssistantBackend>)
        };
    let Some(backend) = backend else {
        return Err(WatcherWakeBlock::Model);
    };
    Ok(WatcherBackend {
        engine: watchers::WatcherEngine::Builtin { backend },
        model: (!model.trim().is_empty()).then_some(model),
        thinking: (!thinking.trim().is_empty()).then_some(thinking),
        token_ceiling,
        compaction_mode,
    })
}

/// Records a fail-closed blocked wake without running a model turn.
async fn record_blocked_watcher_wake(
    store: Arc<fnscope_store::Store>,
    scope: ScopeConfig,
    profile: fnscope_store::WatcherProfile,
    key: &'static str,
    title: &'static str,
    rationale: String,
    manual: bool,
) -> Result<watchers::WatcherRun, String> {
    tokio::task::spawn_blocking(move || {
        watchers::record_blocked_wake(&store, &scope, &profile, key, title, &rationale, manual)
    })
    .await
    .map_err(|error| format!("watcher task failed: {error}"))?
    .map_err(|error| format!("watcher wake failed: {error}"))
}

/// Runs deterministic checks and one bounded Built-in watcher wake turn.
async fn run_watcher_wake(
    state: &AppState,
    scope: &ScopeConfig,
    profile: &fnscope_store::WatcherProfile,
    trigger: watchers::WatcherTrigger,
) -> Result<watchers::WatcherRun, String> {
    if scope.project_root.is_none() {
        return Err("watchers require a stored project scope".to_owned());
    }
    let Some(store) = state.registry.store() else {
        return Err("the system store is unavailable".to_owned());
    };
    let manual = matches!(&trigger, watchers::WatcherTrigger::Manual);
    let conversation_owner = watchers::session_owner(&profile.id);
    let lease = match state
        .turns
        .acquire_queued(
            &session_scope_key(scope),
            &conversation_owner,
            Some(&conversation_owner),
            agent::turns::OwnerKind::Watcher,
        )
        .await
    {
        Ok(lease) => lease,
        Err(reason) => {
            return Err(format!(
                "watcher turn cancelled before it started ({})",
                reason.stop_reason()
            ))
        }
    };
    let resolved = match resolve_watcher_backend(state, profile) {
        Ok(resolved) => resolved,
        Err(WatcherWakeBlock::Engine { engine, reason }) => {
            let rationale = format!("Watcher engine `{engine}` cannot run safely: {reason}");
            let result = record_blocked_watcher_wake(
                store,
                scope.clone(),
                profile.clone(),
                watchers::ENGINE_BLOCKED_KEY,
                "Watcher engine is blocked in this phase",
                rationale,
                manual,
            )
            .await;
            lease.finish(
                if result.is_ok() {
                    "completed"
                } else {
                    "failed"
                },
                None,
            );
            return result;
        }
        Err(WatcherWakeBlock::Model) => {
            let rationale =
                "No Built-in model backend is configured; the watcher cannot form a verdict."
                    .to_owned();
            let result = record_blocked_watcher_wake(
                store,
                scope.clone(),
                profile.clone(),
                watchers::MODEL_UNAVAILABLE_KEY,
                "Watcher model is not configured",
                rationale,
                manual,
            )
            .await;
            lease.finish(
                if result.is_ok() {
                    "completed"
                } else {
                    "failed"
                },
                None,
            );
            return result;
        }
    };
    let deps = watchers::WatcherWakeDeps {
        store: Arc::clone(&store),
        terminal: Arc::clone(&state.terminal),
        runs: Arc::clone(&state.runs),
        rescan: Arc::clone(&state.rescan),
        ui: state.ui_bridge(),
        engine: resolved.engine,
        mcp_base_url: format!("http://127.0.0.1:{}", state.bind.port()),
        model: resolved.model,
        thinking: resolved.thinking,
        token_ceiling: resolved.token_ceiling,
        compaction_mode: resolved.compaction_mode,
        cancel: lease.cancel_token(),
        turn_id: Some(lease.id().to_owned()),
    };
    let scope = scope.clone();
    let profile = profile.clone();
    let result = tokio::task::spawn_blocking(move || {
        watchers::wake_watcher(&deps, &scope, &profile, trigger)
    })
    .await
    .map_err(|error| format!("watcher task failed: {error}"))?
    .map_err(|error| format!("watcher wake failed: {error}"));
    match &result {
        Ok(_) => lease.finish("completed", None),
        Err(error) => lease.finish("failed", Some(error)),
    }
    result
}

/// Runs one bounded read-only human chat turn without touching findings or scope state.
async fn run_watcher_chat(
    state: &AppState,
    scope: &ScopeConfig,
    profile: &fnscope_store::WatcherProfile,
    message: &str,
) -> Result<(), String> {
    if scope.project_root.is_none() {
        return Err("watchers require a stored project scope".to_owned());
    }
    let Some(store) = state.registry.store() else {
        return Err("the system store is unavailable".to_owned());
    };
    let conversation_owner = watchers::session_owner(&profile.id);
    let lease = match state
        .turns
        .acquire_queued(
            &session_scope_key(scope),
            &conversation_owner,
            None,
            agent::turns::OwnerKind::Human,
        )
        .await
    {
        Ok(lease) => lease,
        Err(reason) => {
            return Err(format!(
                "watcher chat turn cancelled before it started ({})",
                reason.stop_reason()
            ))
        }
    };
    let resolved = match resolve_watcher_backend(state, profile) {
        Ok(resolved) => resolved,
        Err(WatcherWakeBlock::Engine { engine, reason }) => {
            lease.finish("failed", Some("watcher engine blocked"));
            return Err(format!(
                "Watcher engine `{engine}` cannot reply safely: {reason}"
            ));
        }
        Err(WatcherWakeBlock::Model) => {
            lease.finish("failed", Some("watcher model unavailable"));
            return Err(
                "No Built-in model backend is configured; the watcher cannot reply.".to_owned(),
            );
        }
    };
    let deps = watchers::WatcherWakeDeps {
        store: Arc::clone(&store),
        terminal: Arc::clone(&state.terminal),
        runs: Arc::clone(&state.runs),
        rescan: Arc::clone(&state.rescan),
        ui: state.ui_bridge(),
        engine: resolved.engine,
        mcp_base_url: format!("http://127.0.0.1:{}", state.bind.port()),
        model: resolved.model,
        thinking: resolved.thinking,
        token_ceiling: resolved.token_ceiling,
        compaction_mode: resolved.compaction_mode,
        cancel: lease.cancel_token(),
        turn_id: Some(lease.id().to_owned()),
    };
    let scope = scope.clone();
    let profile = profile.clone();
    let message = message.to_owned();
    let result = tokio::task::spawn_blocking(move || {
        watchers::chat_watcher(&deps, &scope, &profile, &message)
    })
    .await
    .map_err(|error| format!("watcher chat task failed: {error}"))?
    .map(|_answer| ())
    .map_err(|error| format!("watcher chat failed: {error}"));
    match &result {
        Ok(()) => lease.finish("completed", None),
        Err(error) => lease.finish("failed", Some(error)),
    }
    result
}

/// Serializes one watcher's session metadata, transcript and mapped agent row.
fn watcher_session_payload(
    store: &fnscope_store::Store,
    scope: &ScopeConfig,
    watcher_id: &str,
) -> anyhow::Result<Value> {
    let owner = watchers::session_owner(watcher_id);
    let key = session_scope_key(scope);
    let session = store.get_assistant_session_for_owner(&key, &owner)?;
    let messages = match &session {
        Some(session) => store.list_assistant_messages(&session.id, MAX_SESSION_MESSAGES)?,
        None => Vec::new(),
    };
    let agent_session = store
        .list_agent_sessions(&scope.id)?
        .into_iter()
        .find(|row| row.owner_key.as_deref() == Some(owner.as_str()));
    let session_view: Option<assistant::AssistantSessionView> = session.as_ref().map(Into::into);
    let message_views: Vec<assistant::AssistantMessageView> =
        messages.iter().map(Into::into).collect();
    let agent_view: Option<AgentSessionView> = agent_session.map(Into::into);
    Ok(json!({
        "watcherId": watcher_id,
        "session": session_view,
        "messages": message_views,
        "agentSession": agent_view,
    }))
}

/// A human ask starts a fresh watcher streak, so only automatic continuations cap.
async fn note_human_watcher_activity(state: &AppState, project_scope: &str) {
    let Some(store) = state.registry.store() else {
        return;
    };
    let project_scope = project_scope.to_owned();
    let _ =
        tokio::task::spawn_blocking(move || store.reset_watcher_turns_for_project(&project_scope))
            .await;
}

/// Schedules watcher verdict wakes after a clean final without holding the
/// completed conversation lease or delaying its response.
///
/// Cycles are serialized per project so two quick main turns still collect
/// watcher verdicts in seal order.
fn spawn_wake_watchers_after_final(state: &Arc<AppState>, scope: &ScopeConfig, answer: &str) {
    if scope.project_root.is_none() {
        return;
    }
    let state = Arc::clone(state);
    let scope = scope.clone();
    let answer = answer.to_owned();
    tokio::spawn(async move {
        let lane = {
            let mut lanes = state
                .watcher_wakes
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            Arc::clone(
                lanes
                    .entry(scope.id.clone())
                    .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))),
            )
        };
        let _guard = lane.lock().await;
        wake_watchers_after_final(&state, &scope, &answer).await;
    });
}

/// Wakes every enabled watcher for one project after a clean final seal, in order.
///
/// All verdicts for one seal are collected before any countdown starts; any
/// `halt` is a project-wide veto that drains every pending project countdown.
async fn wake_watchers_after_final(state: &Arc<AppState>, scope: &ScopeConfig, answer: &str) {
    if scope.project_root.is_none() {
        return;
    }
    let Some(store) = state.registry.store() else {
        return;
    };
    let project_scope = scope.id.clone();
    let store_for_list = Arc::clone(&store);
    let project_for_list = project_scope.clone();
    let listed = tokio::task::spawn_blocking(
        move || -> anyhow::Result<(Vec<fnscope_store::WatcherProfile>, Vec<fnscope_store::WatcherScopeState>)> {
            let profiles = store_for_list.list_watcher_profiles()?;
            let states = store_for_list.list_watcher_scope_states(&project_for_list)?;
            Ok((profiles, states))
        },
    )
    .await;
    let Ok(Ok((profiles, states))) = listed else {
        return;
    };
    let mut results: Vec<(fnscope_store::WatcherProfile, watchers::WatcherRun)> = Vec::new();
    let mut halt_actor: Option<(String, String)> = None;
    for profile in profiles {
        if !profile.enabled {
            continue;
        }
        let Some(row) = states.iter().find(|row| row.watcher_id == profile.id) else {
            continue;
        };
        if !row.enabled {
            continue;
        }
        if !watchers::auto_wake_allowed(&profile, Some(row)) {
            let max_turns = profile.max_consecutive_turns.max(1);
            if row.consecutive_turns >= max_turns {
                let rationale = format!(
                    "Watcher reached maxConsecutiveTurns ({max_turns}); automatic wake was blocked."
                );
                state.watcher_presence.record_stop(
                    &project_scope,
                    &profile.id,
                    "turn_limit",
                    &rationale,
                );
                let _ = record_blocked_watcher_wake(
                    Arc::clone(&store),
                    scope.clone(),
                    profile.clone(),
                    watchers::TURN_LIMIT_KEY,
                    "Watcher turn limit reached",
                    rationale,
                    false,
                )
                .await;
            }
            continue;
        }
        let trigger = watchers::WatcherTrigger::FinalSeal {
            answer: answer.to_owned(),
        };
        match run_watcher_wake(state, scope, &profile, trigger).await {
            Ok(run) => {
                if run.verdict == "halt" && halt_actor.is_none() {
                    let label = if profile.name.trim().is_empty() {
                        profile.id.clone()
                    } else {
                        profile.name.trim().to_owned()
                    };
                    halt_actor = Some((profile.id.clone(), label));
                }
                results.push((profile, run));
            }
            Err(error) => eprintln!("watcher `{}` wake failed: {error}", profile.id),
        }
    }
    if let Some((actor_id, actor_label)) = halt_actor {
        state
            .watcher_presence
            .halt(&project_scope, &actor_id, &actor_label);
        for (profile, run) in &results {
            if profile.id == actor_id
                || profile.mode != "auto_continue"
                || run.verdict == "halt"
                || !run
                    .next_prompt
                    .as_deref()
                    .is_some_and(|text| !text.trim().is_empty())
            {
                continue;
            }
            // A halt vetoes every auto-continue from the same seal; each
            // vetoed watcher still wakes the human with its own stop notice.
            state.watcher_presence.record_stop(
                &project_scope,
                &profile.id,
                "halt",
                &format!("Auto-continue vetoed: `{actor_label}` halted."),
            );
        }
        return;
    }
    for (profile, run) in results {
        if profile.mode != "auto_continue" || run.verdict == "halt" {
            continue;
        }
        let Some(prompt) = run
            .next_prompt
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
        else {
            continue;
        };
        // Re-read the state after the wake: it counted as one turn toward the cap.
        let store_for_state = Arc::clone(&store);
        let project_for_state = project_scope.clone();
        let watcher_for_state = profile.id.clone();
        let row = tokio::task::spawn_blocking(move || {
            store_for_state.get_watcher_scope_state(&project_for_state, &watcher_for_state)
        })
        .await
        .ok()
        .and_then(Result::ok)
        .flatten();
        if !watchers::auto_wake_allowed(&profile, row.as_ref()) {
            let max_turns = profile.max_consecutive_turns.max(1);
            let rationale = format!(
                "Watcher reached maxConsecutiveTurns ({max_turns}); auto-continue was blocked."
            );
            state.watcher_presence.record_stop(
                &project_scope,
                &profile.id,
                "turn_limit",
                &rationale,
            );
            let _ = record_blocked_watcher_wake(
                Arc::clone(&store),
                scope.clone(),
                profile.clone(),
                watchers::TURN_LIMIT_KEY,
                "Watcher turn limit reached",
                rationale,
                false,
            )
            .await;
            continue;
        }
        let token = state.watcher_presence.schedule(
            &project_scope,
            &profile,
            &prompt,
            profile.countdown_seconds,
        );
        spawn_watcher_countdown(
            Arc::clone(state),
            project_scope.clone(),
            profile.id.clone(),
            token,
        );
    }
}

/// Drives one pending countdown task until it fires, is paused, or is cancelled.
fn spawn_watcher_countdown(
    state: Arc<AppState>,
    project_scope: String,
    watcher_id: String,
    token: u64,
) {
    tokio::spawn(async move {
        loop {
            match state
                .watcher_presence
                .poll(&project_scope, &watcher_id, token)
            {
                watchers::CountdownPoll::Gone => break,
                watchers::CountdownPoll::Paused => {
                    tokio::time::sleep(std::time::Duration::from_millis(
                        watchers::COUNTDOWN_POLL_MS,
                    ))
                    .await;
                }
                watchers::CountdownPoll::Waiting(remaining) => {
                    let cap = std::time::Duration::from_millis(watchers::COUNTDOWN_POLL_MS);
                    let floor = std::time::Duration::from_millis(10);
                    tokio::time::sleep(remaining.min(cap).max(floor)).await;
                }
                watchers::CountdownPoll::Ready(prompt) => {
                    dispatch_watcher_auto_continue(&state, &project_scope, &watcher_id, &prompt)
                        .await;
                    break;
                }
            }
        }
    });
}

/// Submits one watcher's pending prompt through the normal assistant route.
async fn dispatch_watcher_auto_continue(
    state: &Arc<AppState>,
    project_scope: &str,
    watcher_id: &str,
    prompt: &str,
) {
    let Some(scope) = state.registry.scope(project_scope) else {
        return;
    };
    let Some(store) = state.registry.store() else {
        return;
    };
    let profile = match store.get_watcher_profile(watcher_id) {
        Ok(Some(profile)) => profile,
        _ => {
            state.watcher_presence.record_stop(
                project_scope,
                watcher_id,
                "disabled",
                "Auto-continue stopped: the watcher no longer exists.",
            );
            return;
        }
    };
    if !profile.enabled || profile.mode != "auto_continue" {
        state.watcher_presence.record_stop(
            project_scope,
            watcher_id,
            "disabled",
            "Auto-continue stopped: the watcher is disabled or no longer in auto-continue mode.",
        );
        return;
    }
    let conversation_key = session_scope_key(&scope);
    let origin = watchers::session_owner(watcher_id);
    let lease = match state
        .turns
        .acquire_queued(
            &conversation_key,
            "main",
            Some(&origin),
            agent::turns::OwnerKind::Watcher,
        )
        .await
    {
        Ok(lease) => lease,
        Err(reason) => {
            state.watcher_presence.record_stop(
                project_scope,
                watcher_id,
                reason.stop_reason(),
                "Stopped: watcher auto-continue was cancelled before it started.",
            );
            return;
        }
    };
    // Revalidate after waiting: a queued watcher can be disabled, hit its cap
    // or disappear before a busy main conversation becomes idle.
    let profile = match store.get_watcher_profile(watcher_id) {
        Ok(Some(profile)) if profile.enabled && profile.mode == "auto_continue" => profile,
        _ => {
            lease.finish("cancelled", Some("watcher disabled before dequeue"));
            state.watcher_presence.record_stop(
                project_scope,
                watcher_id,
                "disabled",
                "Auto-continue stopped: the watcher is disabled or no longer in auto-continue mode.",
            );
            return;
        }
    };
    let store_for_state = Arc::clone(&store);
    let project_for_state = project_scope.to_owned();
    let watcher_for_state = watcher_id.to_owned();
    let row = tokio::task::spawn_blocking(move || {
        store_for_state.get_watcher_scope_state(&project_for_state, &watcher_for_state)
    })
    .await
    .ok()
    .and_then(Result::ok)
    .flatten();
    if !row.as_ref().is_some_and(|row| row.enabled) {
        lease.finish("cancelled", Some("watcher disabled before dequeue"));
        state.watcher_presence.record_stop(
            project_scope,
            watcher_id,
            "disabled",
            "Auto-continue stopped: the watcher is disabled for this project.",
        );
        return;
    }
    if !watchers::auto_wake_allowed(&profile, row.as_ref()) {
        let max_turns = profile.max_consecutive_turns.max(1);
        let rationale = format!(
            "Watcher reached maxConsecutiveTurns ({max_turns}); auto-continue was stopped."
        );
        lease.finish(
            "cancelled",
            Some("watcher turn limit reached before dequeue"),
        );
        state
            .watcher_presence
            .record_stop(project_scope, watcher_id, "turn_limit", &rationale);
        let _ = record_blocked_watcher_wake(
            Arc::clone(&store),
            scope.clone(),
            profile.clone(),
            watchers::TURN_LIMIT_KEY,
            "Watcher turn limit reached",
            rationale,
            false,
        )
        .await;
        return;
    }
    let prompt = prompt.trim();
    if prompt.is_empty() {
        lease.finish("cancelled", Some("empty watcher prompt"));
        state.watcher_presence.record_stop(
            project_scope,
            watcher_id,
            "disabled",
            "Auto-continue stopped: the watcher prompt was empty.",
        );
        return;
    }
    let request = assistant::AssistantRequest {
        question: prompt.to_owned(),
        agent_loop: true,
        mode: "build".to_owned(),
        access: "full".to_owned(),
        origin: Some(origin),
        ..Default::default()
    };
    let response = answer_in_scope_with_turn(state, project_scope, request, Some(lease)).await;
    if !response.status().is_success() {
        let status = response.status();
        let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .unwrap_or_default();
        let text = String::from_utf8_lossy(&body);
        let rationale = format!(
            "Watcher auto-continue dispatch failed ({status}): {}",
            clip_text(text.trim(), 240)
        );
        state.watcher_presence.record_stop(
            project_scope,
            watcher_id,
            "dispatch_failed",
            &rationale,
        );
        let _ = record_blocked_watcher_wake(
            Arc::clone(&store),
            scope.clone(),
            profile.clone(),
            watchers::DISPATCH_FAILED_KEY,
            "Auto-continue dispatch failed",
            rationale,
            false,
        )
        .await;
    }
}

/// Body of `POST /api/scopes/{id}/watchers/{watcher_id}/countdown`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WatcherCountdownBody {
    /// pause | resume | cancel | take_over.
    #[serde(default)]
    action: String,
}

/// POST /api/scopes/{id}/watchers/{watcher_id}/countdown - human control.
async fn scoped_watcher_countdown(
    State(state): State<Arc<AppState>>,
    AxumPath((id, watcher_id)): AxumPath<(String, String)>,
    Json(body): Json<WatcherCountdownBody>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    match body.action.trim() {
        "pause" => match state.watcher_presence.pause(&scope.id, &watcher_id) {
            Some(countdown) => Json(json!({ "ok": true, "countdown": countdown })).into_response(),
            None => error_response(
                StatusCode::NOT_FOUND,
                format!("no active countdown for watcher: {watcher_id}"),
            ),
        },
        "resume" => match state.watcher_presence.resume(&scope.id, &watcher_id) {
            Some(countdown) => Json(json!({ "ok": true, "countdown": countdown })).into_response(),
            None => error_response(
                StatusCode::NOT_FOUND,
                format!("no paused countdown for watcher: {watcher_id}"),
            ),
        },
        "cancel" => {
            if state.watcher_presence.cancel(&scope.id, &watcher_id) {
                Json(json!({ "ok": true })).into_response()
            } else {
                error_response(
                    StatusCode::NOT_FOUND,
                    format!("no active countdown for watcher: {watcher_id}"),
                )
            }
        }
        "take_over" => match state.watcher_presence.take_over(&scope.id, &watcher_id) {
            Some(prompt) => Json(json!({ "ok": true, "prompt": prompt })).into_response(),
            None => error_response(
                StatusCode::NOT_FOUND,
                format!("no active countdown for watcher: {watcher_id}"),
            ),
        },
        other => error_response(
            StatusCode::BAD_REQUEST,
            format!("unknown countdown action: {other}"),
        ),
    }
}

/// Body of the direct watcher chat route.
#[derive(Deserialize)]
struct WatcherChatBody {
    /// Direct human message; normalized like an assistant question.
    #[serde(default)]
    message: String,
}

/// GET /api/scopes/{id}/watchers/{watcher_id}/session - transcript and mapped session.
async fn scoped_watcher_session(
    State(state): State<Arc<AppState>>,
    AxumPath((id, watcher_id)): AxumPath<(String, String)>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return unknown_scope(&id);
    };
    match store.get_watcher_profile(&watcher_id) {
        Ok(Some(_)) => {}
        Ok(None) => {
            return error_response(
                StatusCode::NOT_FOUND,
                format!("unknown watcher: {watcher_id}"),
            )
        }
        Err(error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("could not load the watcher: {error}"),
            )
        }
    }
    let payload_scope = scope;
    let payload_watcher = watcher_id;
    let loaded = tokio::task::spawn_blocking(move || {
        watcher_session_payload(&store, &payload_scope, &payload_watcher)
    })
    .await;
    match loaded {
        Ok(Ok(payload)) => Json(payload).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not read the watcher session: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("watcher session task failed: {error}"),
        ),
    }
}

/// POST /api/scopes/{id}/watchers/{watcher_id}/chat - direct read-only chat turn.
async fn scoped_watcher_chat(
    State(state): State<Arc<AppState>>,
    AxumPath((id, watcher_id)): AxumPath<(String, String)>,
    Json(body): Json<WatcherChatBody>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return unknown_scope(&id);
    };
    let profile = match store.get_watcher_profile(&watcher_id) {
        Ok(Some(profile)) => profile,
        Ok(None) => {
            return error_response(
                StatusCode::NOT_FOUND,
                format!("unknown watcher: {watcher_id}"),
            )
        }
        Err(error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("could not load the watcher: {error}"),
            )
        }
    };
    let message = match assistant::normalize_question(&body.message) {
        Ok(message) => message,
        Err(message) => return error_response(StatusCode::BAD_REQUEST, message),
    };
    // A direct human message is human presence: it starts a fresh streak and stops
    // any pending countdown rather than racing it.
    note_human_watcher_activity(&state, &scope.id).await;
    state
        .watcher_presence
        .human_preempt(&scope.id, "Stopped: the human sent a message to a watcher.");
    if let Err(message) = run_watcher_chat(&state, &scope, &profile, &message).await {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, message);
    }
    let payload_scope = scope;
    let payload_watcher = watcher_id;
    let loaded = tokio::task::spawn_blocking(move || {
        let mut payload = watcher_session_payload(&store, &payload_scope, &payload_watcher)?;
        payload["ok"] = json!(true);
        Ok::<Value, anyhow::Error>(payload)
    })
    .await;
    match loaded {
        Ok(Ok(payload)) => Json(payload).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not read the watcher session: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("watcher session task failed: {error}"),
        ),
    }
}

/// POST /api/scopes/{id}/watchers/{watcher_id}/run - run checks and wake the watcher.
async fn scoped_watcher_run(
    State(state): State<Arc<AppState>>,
    AxumPath((id, watcher_id)): AxumPath<(String, String)>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return unknown_scope(&id);
    };
    let profile = match store.get_watcher_profile(&watcher_id) {
        Ok(Some(profile)) => profile,
        Ok(None) => {
            return error_response(
                StatusCode::NOT_FOUND,
                format!("unknown watcher: {watcher_id}"),
            )
        }
        Err(error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("could not load the watcher: {error}"),
            )
        }
    };
    // A manual run cancels its own pending countdown first so a stale prompt
    // cannot race the fresh verdict, and works regardless of project enablement.
    state.watcher_presence.cancel(&scope.id, &watcher_id);
    match run_watcher_wake(&state, &scope, &profile, watchers::WatcherTrigger::Manual).await {
        Ok(run) => {
            // A fresh manual run replaces any stale stop or cancellation notice.
            state.watcher_presence.clear_stop(&scope.id, &watcher_id);
            Json(run).into_response()
        }
        Err(message) => error_response(StatusCode::INTERNAL_SERVER_ERROR, message),
    }
}

/// POST /api/scopes/{id}/watchers/{watcher_id}/reset - forget the mapped session.
async fn scoped_watcher_reset(
    State(state): State<Arc<AppState>>,
    AxumPath((id, watcher_id)): AxumPath<(String, String)>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return unknown_scope(&id);
    };
    let project_scope = scope.id.clone();
    let session_scope = crate::session_scope_key(&scope);
    let owner = watchers::session_owner(&watcher_id);
    state.watcher_presence.cancel(&scope.id, &watcher_id);
    state.watcher_presence.clear_stop(&scope.id, &watcher_id);
    match tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
        store.reset_watcher_scope_state(&project_scope, &watcher_id)?;
        // Reset forgets the persistent watcher conversation itself, not only its pointer.
        store.delete_assistant_session_for_owner(&session_scope, &owner)?;
        // The session tree row is mapped to the same owner, so it goes too.
        store.delete_agent_session_by_owner(&project_scope, &owner)?;
        Ok(())
    })
    .await
    {
        Ok(Ok(())) => Json(json!({ "ok": true })).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not reset the watcher session: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("watcher reset task failed: {error}"),
        ),
    }
}

/// Query for the project-wide open findings route.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FindingsQuery {
    /// Optional watcher id filter; `watcher` is accepted as a short alias.
    #[serde(default, alias = "watcher")]
    watcher_id: Option<String>,
}

/// GET /api/scopes/{id}/findings - unresolved watcher findings for one project.
async fn scoped_findings(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<FindingsQuery>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return Json(json!({ "findings": [] })).into_response();
    };
    let project_scope = scope.id.clone();
    let watcher_id = query
        .watcher_id
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let listed = tokio::task::spawn_blocking(move || {
        store.list_open_findings(&project_scope, watcher_id.as_deref())
    })
    .await;
    match listed {
        Ok(Ok(rows)) => {
            let findings: Vec<Value> = rows
                .into_iter()
                .map(|finding| {
                    json!({
                        "watcherId": finding.watcher_id,
                        "key": finding.finding_key,
                        "severity": finding.severity,
                        "title": finding.title,
                        "detail": finding.detail,
                        "createdAt": finding.created_at,
                    })
                })
                .collect();
            Json(json!({ "findings": findings })).into_response()
        }
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not list findings: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("findings task failed: {error}"),
        ),
    }
}

/// Body of a permission decision.
#[derive(Deserialize)]
struct AgentPermissionReply {
    reply: String,
    #[serde(default)]
    feedback: Option<String>,
}

/// POST /api/scopes/{id}/assistant/scopes/{scope_id}/permissions/{call_id}.
async fn scoped_agent_permission_reply(
    State(state): State<Arc<AppState>>,
    AxumPath((id, scope_id, call_id)): AxumPath<(String, String, String)>,
    Json(body): Json<AgentPermissionReply>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return unknown_scope(&id);
    };
    let Some(reply) = agent::permission::parse_reply(&body.reply, body.feedback) else {
        return error_response(
            StatusCode::BAD_REQUEST,
            "reply must be once, always or reject".to_owned(),
        );
    };
    let session_id = match store.get_assistant_session(&session_scope_key(&scope)) {
        Ok(Some(session)) => session.id,
        Ok(None) => {
            return error_response(
                StatusCode::NOT_FOUND,
                "no pending permission request for this call".to_owned(),
            )
        }
        Err(error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("could not resolve the permission session: {error}"),
            )
        }
    };
    if agent::permission::reply(&session_id, scope_id.trim(), call_id.trim(), reply) {
        Json(json!({ "ok": true, "replied": true })).into_response()
    } else {
        error_response(
            StatusCode::NOT_FOUND,
            "no pending permission request for this call".to_owned(),
        )
    }
}

/// Body of one UI acknowledgement.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UiAckRequest {
    /// False when the browser handler failed.
    #[serde(default)]
    ok: Option<bool>,
    /// Refreshed screen snapshot; missing is still an acknowledgement.
    #[serde(default)]
    snapshot: Option<serde_json::Value>,
    /// Optional captured JPEG/PNG/WebP image.
    #[serde(default)]
    image: Option<agent::ui_bridge::UiImage>,
    /// Optional structured payload such as terminal output.
    #[serde(default)]
    data: Option<serde_json::Value>,
    /// Optional failure reason.
    #[serde(default)]
    error: Option<String>,
}

/// Validates one image acknowledgement before it can reach the model.
fn validate_ack_image(image: &agent::ui_bridge::UiImage) -> Result<(), String> {
    let mime = image.mime.trim().to_ascii_lowercase();
    if !matches!(mime.as_str(), "image/jpeg" | "image/png" | "image/webp") {
        return Err("ui-ack image mime must be image/jpeg, image/png or image/webp".to_owned());
    }
    let data = image.data.trim();
    if data.is_empty() {
        return Err("ui-ack image data must not be empty".to_owned());
    }
    if data.len() > fnscope_server_asset_image_limit() {
        return Err("ui-ack image is too large".to_owned());
    }
    Ok(())
}

/// Matches the assistant data-URL budget (~2 MB decoded).
fn fnscope_server_asset_image_limit() -> usize {
    crate::assistant::MAX_IMAGE_CHARS
}

/// POST /api/scopes/{id}/assistant/ui-ack/{command_id}.
async fn scoped_ui_ack(
    State(state): State<Arc<AppState>>,
    AxumPath((id, command_id)): AxumPath<(String, String)>,
    Json(body): Json<UiAckRequest>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    if state.registry.scope(&id).is_none() {
        return unknown_scope(&id);
    }
    if let Some(image) = body.image.as_ref() {
        if let Err(message) = validate_ack_image(image) {
            return error_response(StatusCode::BAD_REQUEST, message);
        }
    }
    let snapshot = body.snapshot.unwrap_or_else(|| json!({}));
    let ack = agent::ui_bridge::UiAck {
        ok: body.ok.unwrap_or(true),
        snapshot,
        image: body.image,
        data: body.data,
        error: body.error,
    };
    if agent::ui_bridge::reply_ack(command_id.trim(), ack) {
        Json(json!({ "ok": true, "acked": true })).into_response()
    } else {
        error_response(
            StatusCode::NOT_FOUND,
            "no pending UI command for this id".to_owned(),
        )
    }
}

/// Body of the per-session settings routes.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AssistantSessionSettingsRequest {
    /// 16000, 50000 or 200000.
    #[serde(default)]
    token_ceiling: i64,
    /// deterministic or llm.
    #[serde(default)]
    compaction_mode: String,
}

/// POST /api/assistant/session/settings — update one scope's session budget.
async fn assistant_session_settings(
    State(state): State<Arc<AppState>>,
    Query(query): Query<AssistantSessionQuery>,
    Json(request): Json<AssistantSessionSettingsRequest>,
) -> Response {
    let requested = query.scope_id.trim();
    if requested.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "scopeId is required".to_owned());
    }
    let Some(scope) = find_session_scope(&state, requested) else {
        return unknown_scope(requested);
    };
    session_settings_response(&state, &scope, request).await
}

/// POST /api/scopes/{id}/assistant/session/settings — scoped settings alias.
async fn scoped_assistant_session_settings(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(request): Json<AssistantSessionSettingsRequest>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    session_settings_response(&state, &scope, request).await
}

/// Validates and stores one session's ceiling/mode, returning the hydrated archive.
async fn session_settings_response(
    state: &AppState,
    scope: &ScopeConfig,
    request: AssistantSessionSettingsRequest,
) -> Response {
    if !ai_settings::TOKEN_CEILINGS.contains(&request.token_ceiling) {
        return error_response(
            StatusCode::BAD_REQUEST,
            "token ceiling must be 16000, 50000 or 200000".to_owned(),
        );
    }
    let compaction_mode = request.compaction_mode.trim().to_owned();
    if !ai_settings::COMPACTION_MODES.contains(&compaction_mode.as_str()) {
        return error_response(
            StatusCode::BAD_REQUEST,
            "compaction mode must be deterministic or llm".to_owned(),
        );
    }
    let Some(store) = state.registry.store() else {
        return unknown_scope(&scope.id);
    };
    let key = session_scope_key(scope);
    let token_ceiling = request.token_ceiling;
    let loaded = tokio::task::spawn_blocking(
        move || -> anyhow::Result<assistant::AssistantSessionResponse> {
            let session = store.get_or_create_assistant_session(&key)?;
            store.set_assistant_settings(&session.id, token_ceiling, &compaction_mode)?;
            let session = store.get_or_create_assistant_session(&key)?;
            let messages = store.list_assistant_messages(&session.id, MAX_SESSION_MESSAGES)?;
            let pending = session::pending_views(&store.list_session_inbox(&session.id)?);
            Ok(assistant::AssistantSessionResponse {
                session: (&session).into(),
                messages: messages.iter().map(Into::into).collect(),
                pending,
            })
        },
    )
    .await;
    match loaded {
        Ok(Ok(body)) => Json(body).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("cannot update the assistant session: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("assistant session task failed: {error}"),
        ),
    }
}

/// Most archived turns returned by one session route call.
const MAX_SESSION_MESSAGES: usize = 10_000;

/// Returns an assistant-shaped error body so the panel can render one shape.
fn assistant_error(status: StatusCode, message: String) -> Response {
    (
        status,
        Json(assistant::AssistantResponse {
            ok: false,
            turn_id: None,
            answer: None,
            error: Some(message),
            context: None,
            session_id: None,
            user_seq: None,
            assistant_seq: None,
            assistant_status: None,
            wrote: false,
            model: None,
            usage: None,
            duration_ms: None,
        }),
    )
        .into_response()
}

/// Failure response that still names the persisted turns and their final status.
fn assistant_error_archived(
    status: StatusCode,
    message: String,
    archived: Option<&ArchivedAsk>,
    assistant_status: &str,
) -> Response {
    (
        status,
        Json(assistant::AssistantResponse {
            ok: false,
            turn_id: None,
            answer: None,
            error: Some(message),
            context: None,
            session_id: archived.map(|archived| archived.session_id.clone()),
            user_seq: archived.map(|archived| archived.user_seq),
            assistant_seq: archived.map(|archived| archived.assistant_seq),
            assistant_status: archived.map(|_| assistant_status.to_owned()),
            wrote: false,
            model: None,
            usage: None,
            duration_ms: None,
        }),
    )
        .into_response()
}

/// Reports whether the optional local voice provider is reachable.
async fn voice_status() -> Json<voice::VoiceStatus> {
    let config = voice::VoiceConfig::from_env();
    let status = tokio::task::spawn_blocking(move || config.status())
        .await
        .unwrap_or_else(|_| voice::VoiceStatus::unavailable());
    Json(status)
}

/// Proxies one synthesis call; the provider's WAV bytes go back unchanged.
async fn voice_tts(Json(request): Json<voice::VoiceTtsRequest>) -> Response {
    let config = voice::VoiceConfig::from_env();
    match tokio::task::spawn_blocking(move || config.synthesize(&request)).await {
        Ok(Ok(bytes)) => {
            ([(header::CONTENT_TYPE, "audio/wav")], Bytes::from(bytes)).into_response()
        }
        Ok(Err(message)) => voice_error(StatusCode::BAD_GATEWAY, message),
        Err(error) => voice_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("voice task failed: {error}"),
        ),
    }
}

/// Proxies one raw audio window to the provider and returns its transcript JSON.
async fn voice_stt(
    Query(query): Query<voice::VoiceSttQuery>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("audio/wav")
        .to_owned();
    let config = voice::VoiceConfig::from_env();
    match tokio::task::spawn_blocking(move || config.transcribe(&query, &body, &content_type)).await
    {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(message)) => voice_error(StatusCode::BAD_GATEWAY, message),
        Err(error) => voice_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("voice task failed: {error}"),
        ),
    }
}

/// One small error shape; it never includes the provider token.
fn voice_error(status: StatusCode, message: String) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

/// Terminal routes spawn shells, so they exist only for a loopback listener,
/// unless a local development server explicitly opts in with
/// `FNSCOPE_ALLOW_REMOTE_TERMINAL=1` (for a WSL server reached through its IP).
fn terminal_loopback_only(state: &AppState) -> Result<(), Response> {
    let opted_in = std::env::var("FNSCOPE_ALLOW_REMOTE_TERMINAL")
        .map(|value| value == "1")
        .unwrap_or(false);
    if state.bind.ip().is_loopback() || opted_in {
        Ok(())
    } else {
        Err(error_response(
            StatusCode::FORBIDDEN,
            "terminal routes require a loopback listener".to_owned(),
        ))
    }
}

/// Body of `POST /api/terminal/sessions/{id}/input`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TerminalInput {
    input: String,
}

/// Body of `POST /api/terminal/sessions/{id}/resize`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TerminalResize {
    rows: u16,
    cols: u16,
}

/// Query of `GET /api/terminal/sessions/{id}/output`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TerminalReadQuery {
    #[serde(default)]
    lines: Option<usize>,
}

/// Lists every live PTY session.
async fn terminal_sessions_list(State(state): State<Arc<AppState>>) -> Response {
    if let Err(response) = terminal_loopback_only(&state) {
        return response;
    }
    Json(json!({ "sessions": state.terminal.list() })).into_response()
}

/// Spawns one user shell or agent command session.
async fn terminal_sessions_create(
    State(state): State<Arc<AppState>>,
    Json(request): Json<terminal::session::CreateRequest>,
) -> Response {
    if let Err(response) = terminal_loopback_only(&state) {
        return response;
    }
    match state.terminal.create(request) {
        Ok(view) => Json(view).into_response(),
        Err(message) => error_response(StatusCode::BAD_REQUEST, message),
    }
}

/// Writes raw input, including Ctrl+C.
async fn terminal_session_input(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(request): Json<TerminalInput>,
) -> Response {
    if let Err(response) = terminal_loopback_only(&state) {
        return response;
    }
    let Some(session) = state.terminal.get(&id) else {
        return error_response(
            StatusCode::NOT_FOUND,
            format!("unknown terminal session: {id}"),
        );
    };
    match session.write(&request.input) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(message) => error_response(StatusCode::BAD_REQUEST, message),
    }
}

/// Resizes one PTY.
async fn terminal_session_resize(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(request): Json<TerminalResize>,
) -> Response {
    if let Err(response) = terminal_loopback_only(&state) {
        return response;
    }
    let Some(session) = state.terminal.get(&id) else {
        return error_response(
            StatusCode::NOT_FOUND,
            format!("unknown terminal session: {id}"),
        );
    };
    match session.resize(request.rows, request.cols) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(message) => error_response(StatusCode::BAD_REQUEST, message),
    }
}

/// Returns the ANSI-stripped tail plus the post-exit digest.
async fn terminal_session_output(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<TerminalReadQuery>,
) -> Response {
    if let Err(response) = terminal_loopback_only(&state) {
        return response;
    }
    let Some(session) = state.terminal.get(&id) else {
        return error_response(
            StatusCode::NOT_FOUND,
            format!("unknown terminal session: {id}"),
        );
    };
    let lines = query.lines.unwrap_or(25).clamp(1, 100);
    let exit_code = session.exit_code();
    let duration_ms = session.duration_ms();
    let digest = exit_code.map(|code| {
        session.digest(
            session.command.as_deref().unwrap_or_default(),
            code,
            duration_ms.unwrap_or_default(),
        )
    });
    Json(json!({
        "sessionId": session.id,
        "status": session.status(),
        "exitCode": exit_code,
        "command": session.command,
        "digest": digest,
        "durationMs": duration_ms,
        "text": session.tail(lines),
    }))
    .into_response()
}

/// Kills and removes one session.
async fn terminal_session_delete(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(response) = terminal_loopback_only(&state) {
        return response;
    }
    if state.terminal.remove(&id) {
        StatusCode::NO_CONTENT.into_response()
    } else {
        error_response(
            StatusCode::NOT_FOUND,
            format!("unknown terminal session: {id}"),
        )
    }
}

/// Maps one broadcast item to an SSE event name and data.
///
/// A lagging client gets an explicit `gap` event instead of silently losing
/// bytes, and a closed broadcast simply ends the stream.
fn terminal_sse_payload(
    item: Result<terminal::session::SessionEvent, BroadcastStreamRecvError>,
) -> Option<(&'static str, String)> {
    match item {
        Ok(terminal::session::SessionEvent::Output(bytes)) => Some((
            "output",
            base64::engine::general_purpose::STANDARD.encode(bytes),
        )),
        Ok(terminal::session::SessionEvent::Status { status, exit_code }) => Some((
            "status",
            json!({ "status": status, "exitCode": exit_code }).to_string(),
        )),
        Err(BroadcastStreamRecvError::Lagged(missed)) => {
            Some(("gap", json!({ "missed": missed }).to_string()))
        }
    }
}

/// Streams raw PTY bytes as base64 SSE events plus status changes.
async fn terminal_session_stream(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(response) = terminal_loopback_only(&state) {
        return response;
    }
    let Some(session) = state.terminal.get(&id) else {
        return error_response(
            StatusCode::NOT_FOUND,
            format!("unknown terminal session: {id}"),
        );
    };
    // Subscribe before reading the status so no event falls between the two.
    let receiver = session.subscribe();
    let initial = Event::default()
        .event("status")
        .data(json!({ "status": session.status(), "exitCode": session.exit_code() }).to_string());
    let stream = tokio_stream::once(Ok::<Event, std::convert::Infallible>(initial)).chain(
        BroadcastStream::new(receiver).filter_map(|item| {
            terminal_sse_payload(item)
                .map(|(event, data)| Ok(Event::default().event(event).data(data)))
        }),
    );
    Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response()
}

/// Builds a deterministic trace from the manifest's steps without executing code.
/// Picks a live runner for a per-run `live: true` override.
fn live_mode_for(graph: &FnGraph, request: &InvokeRequest) -> InvokeMode {
    let Some(function) = graph
        .functions
        .iter()
        .find(|function| function.id == request.fn_id)
    else {
        return InvokeMode::Simulate;
    };
    match function
        .file_path
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "ts" | "tsx" | "js" | "jsx" => InvokeMode::Node,
        "py" => InvokeMode::Python,
        "go" => InvokeMode::Go,
        "rs" => InvokeMode::Rust,
        _ => InvokeMode::Simulate,
    }
}

fn simulate(graph: &FnGraph, request: &InvokeRequest) -> InvokeResponse {
    let mut response = InvokeResponse {
        fn_id: Some(request.fn_id.clone()),
        ..Default::default()
    };

    match graph
        .functions
        .iter()
        .find(|function| function.id == request.fn_id)
    {
        Some(function) => {
            for step in &function.steps {
                response.trace.insert(
                    step.id.clone(),
                    TraceEntry {
                        status: "simulated".to_owned(),
                        output: step.output.clone(),
                        fn_id: Some(function.id.clone()),
                        step_id: Some(function.global_step_id(&step.id)),
                        input_ids: step.input_ids.clone(),
                    },
                );
            }
            response.ok = true;
            response.data = Some(json!({
                "simulated": true,
                "function": &function.name,
                "inputs": &request.args,
                "expectedReturnType": &function.returns.type_,
            }));
        }
        None => {
            response.ok = false;
            response.error = Some(format!("unknown fnId: {}", request.fn_id));
        }
    }

    response
}

/// Resolves a function's source file and refuses anything outside the scope root.
///
/// Canonicalization follows symlinks, so a manifest cannot point a runner at a file outside the
/// project even if it contains absolute paths, `..` segments or links.
pub(crate) fn resolve_module(
    graph: &FnGraph,
    function: &FnRecord,
    scan_root: &Path,
) -> Result<(PathBuf, PathBuf), String> {
    let file_path = Path::new(&function.file_path);
    if file_path.is_absolute() {
        return Err("module path must be relative to the scope root".to_owned());
    }

    let root = if scan_root.as_os_str().is_empty() {
        let recorded = PathBuf::from(&graph.root_dir);
        if recorded.is_absolute() {
            recorded
        } else {
            std::env::current_dir()
                .map_err(|err| format!("cannot read current directory: {err}"))?
                .join(recorded)
        }
    } else {
        scan_root.to_path_buf()
    };
    let root =
        std::fs::canonicalize(&root).map_err(|err| format!("cannot resolve scope root: {err}"))?;
    let candidate = root.join(file_path);
    let module =
        std::fs::canonicalize(&candidate).map_err(|err| format!("cannot resolve module: {err}"))?;
    if !module.starts_with(&root) {
        return Err("module path escapes the scope root".to_owned());
    }
    if !module.is_file() {
        return Err("module path is not a file".to_owned());
    }
    Ok((root, module))
}

/// Binds the listener and serves the router until the process is stopped.
pub async fn serve(config: ServerConfig) -> anyhow::Result<()> {
    let listener = tokio::net::TcpListener::bind(config.bind).await?;
    println!("fnscope UI on http://{}", config.bind);
    axum::serve(listener, router(config)).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    use axum::http::{header, Request};
    use fnscope_model::{FnRecord, Parameter, Purity, ReturnShape, Step, StepKind};
    use serde_json::json;
    use tower::ServiceExt;

    /// Sends a request through the router without opening a socket.
    async fn call(app: Router, request: Request<Body>) -> Response {
        app.oneshot(request).await.expect("router must not fail")
    }

    /// Builds a config whose manifest path need not exist.
    fn config(manifest_path: PathBuf, mode: InvokeMode) -> ServerConfig {
        ServerConfig {
            manifest_path,
            bind: "127.0.0.1:0".parse().expect("valid socket address"),
            invoke_mode: mode,
        }
    }

    /// Returns a process-unique timestamp for scratch file names.
    fn stamp() -> u128 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    }

    /// Reads a response body as UTF-8 text.
    async fn body_text(response: Response) -> String {
        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body must be readable");
        String::from_utf8(bytes.to_vec()).expect("body must be UTF-8")
    }

    /// Parses a response body as JSON for the route assertions.
    async fn body_json(response: Response) -> Value {
        serde_json::from_str(&body_text(response).await).expect("body must be JSON")
    }

    /// Sends a POST /api/invoke request with a JSON body.
    fn invoke_request(fn_id: &str, args: Value) -> Request<Body> {
        Request::builder()
            .method("POST")
            .uri("/api/invoke")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "fnId": fn_id, "args": args }).to_string(),
            ))
            .expect("valid invoke request")
    }

    /// Sends an invoke request with an explicit method receiver.
    fn invoke_request_with_receiver(
        fn_id: &str,
        args: Value,
        class_name: &str,
        receiver_args: Value,
    ) -> Request<Body> {
        Request::builder()
            .method("POST")
            .uri("/api/invoke")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({
                    "fnId": fn_id,
                    "args": args,
                    "className": class_name,
                    "receiverArgs": receiver_args,
                })
                .to_string(),
            ))
            .expect("valid invoke request")
    }

    /// Creates a two-step manifest in a unique temp file.
    fn write_sample_manifest() -> PathBuf {
        let graph = FnGraph {
            tool: "fnscope".to_owned(),
            schema_version: "1.0.0".to_owned(),
            generated_at: "2026-11-25T12:00:00Z".to_owned(),
            root_dir: ".".to_owned(),
            functions: vec![FnRecord {
                id: "echo-fn".to_owned(),
                name: "echo".to_owned(),
                module: "echo.js".to_owned(),
                file_path: "echo.js".to_owned(),
                line: 1,
                ast_hash: format!("sha256:{}", "a".repeat(64)),
                runtime: "node20".to_owned(),
                purity: Purity::Pure,
                timeout_ms: 1000,
                description: String::new(),
                returns: ReturnShape {
                    type_: "object".to_owned(),
                    fields: Vec::new(),
                },
                steps: vec![
                    Step {
                        id: "step-1".to_owned(),
                        kind: StepKind::Transform,
                        title: "read input".to_owned(),
                        code: "const value = args.x".to_owned(),
                        output: "value".to_owned(),
                        input_ids: vec!["echo-fn:input:x".to_owned()],
                        ..Default::default()
                    },
                    Step {
                        id: "step-2".to_owned(),
                        kind: StepKind::Return,
                        title: "return value".to_owned(),
                        code: "return value".to_owned(),
                        output: "result".to_owned(),
                        ..Default::default()
                    },
                ],
                parameters: vec![Parameter {
                    name: "x".to_owned(),
                    input_id: "echo-fn:input:x".to_owned(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
        };

        let path = std::env::temp_dir().join(format!(
            "fnscope-manifest-{}-{}.json",
            std::process::id(),
            stamp()
        ));
        std::fs::write(&path, serde_json::to_vec(&graph).expect("graph serializes"))
            .expect("temp manifest must be writable");
        path
    }

    #[tokio::test]
    async fn index_route_serves_embedded_shell() {
        let app = router(config(PathBuf::from("absent.json"), InvokeMode::Simulate));
        let response = call(
            app,
            Request::builder()
                .uri("/")
                .body(Body::empty())
                .expect("valid request"),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let content_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .expect("content type present")
            .to_str()
            .expect("ascii content type");
        assert!(
            content_type.starts_with("text/html"),
            "unexpected content type: {content_type}"
        );
        let body = body_text(response).await;
        for needle in ["<div id=\"root\">", "/theme.js", "/app.js", "/app.css"] {
            assert!(body.contains(needle), "index must contain {needle}");
        }
    }

    #[tokio::test]
    async fn asset_routes_serve_embedded_constants() {
        for (uri, expected, expected_type) in [
            ("/theme.js", THEME_JS, "text/javascript"),
            ("/app.js", APP_JS, "text/javascript"),
            ("/app.css", APP_CSS, "text/css"),
        ] {
            let app = router(config(PathBuf::from("absent.json"), InvokeMode::Simulate));
            let response = call(
                app,
                Request::builder()
                    .uri(uri)
                    .body(Body::empty())
                    .expect("valid request"),
            )
            .await;

            assert_eq!(response.status(), StatusCode::OK, "route {uri}");
            let content_type = response
                .headers()
                .get(header::CONTENT_TYPE)
                .expect("content type present")
                .to_str()
                .expect("ascii content type");
            assert_eq!(content_type, expected_type, "route {uri}");
            let cache = response
                .headers()
                .get(header::CACHE_CONTROL)
                .expect("cache control present")
                .to_str()
                .expect("ascii cache control");
            assert_eq!(cache, "no-store, no-cache, must-revalidate", "route {uri}");
            let pragma = response
                .headers()
                .get(header::PRAGMA)
                .expect("pragma present")
                .to_str()
                .expect("ascii pragma");
            assert_eq!(pragma, "no-cache", "route {uri}");
            assert_eq!(body_text(response).await, expected, "route {uri}");
        }
    }

    #[test]
    fn loopback_origin_on_an_ephemeral_port_is_allowed() {
        let bind: SocketAddr = "127.0.0.1:4310".parse().unwrap();
        assert!(authority_allowed("127.0.0.1:54321", bind));
        assert!(origin_allowed("http://127.0.0.1:54321", bind));
        assert!(origin_allowed("http://localhost:54321", bind));
    }

    #[tokio::test]
    async fn health_reports_ok_and_tool() {
        let app = router(config(PathBuf::from("absent.json"), InvokeMode::Simulate));
        let response = call(
            app,
            Request::builder()
                .uri("/api/health")
                .body(Body::empty())
                .expect("valid request"),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&body_text(response).await).expect("valid JSON");
        assert_eq!(body["ok"], true);
        assert_eq!(body["tool"], "fnscope");
        assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(body["ui_hash"], ui_build_hash());
        assert_ne!(body["ui_hash"], "unknown");
    }

    #[tokio::test]
    async fn tool_manifest_exposes_schema_origin_and_permission() {
        let app = router(config(PathBuf::from("absent.json"), InvokeMode::Simulate));
        let response = call(
            app,
            Request::builder()
                .uri("/api/tools")
                .body(Body::empty())
                .expect("valid request"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&body_text(response).await).expect("valid JSON");
        let tools = body["tools"].as_array().expect("tools array");
        let find = |name: &str| {
            tools
                .iter()
                .find(|entry| entry["name"] == name)
                .unwrap_or_else(|| panic!("missing manifest entry {name}"))
        };
        let switch = find("ui.switchView");
        assert_eq!(switch["origin"], "frontend");
        assert_eq!(switch["permission"], "allow");
        let views = switch["schema"]["properties"]["view"]["enum"]
            .as_array()
            .expect("view enum");
        assert!(views.iter().any(|value| value == "node"));
        let apply = find("workspace.applyFix");
        assert_eq!(apply["origin"], "frontend");
        assert_eq!(apply["schema"]["required"], json!(["patch"]));
        let wire = find("blueprint.wireEdge");
        assert!(wire["schema"]["properties"].get("fnId").is_some());
        assert!(wire["schema"]["properties"].get("draftId").is_none());
        let send = find("terminal.send");
        assert_eq!(send["origin"], "frontend");
        assert_eq!(send["permission"], "ask");
        assert_eq!(find("terminal.run")["permission"], "ask");
        assert_eq!(find("workspace.read_file")["origin"], "backend");
    }

    #[tokio::test]
    async fn fn_graph_returns_404_for_missing_manifest() {
        let missing = std::env::temp_dir().join(format!("fnscope-absent-{}.json", stamp()));
        let app = router(config(missing, InvokeMode::Simulate));
        let response = call(
            app,
            Request::builder()
                .uri("/api/fn-graph.json")
                .body(Body::empty())
                .expect("valid request"),
        )
        .await;

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let body: Value = serde_json::from_str(&body_text(response).await).expect("valid JSON");
        assert!(body["error"]
            .as_str()
            .expect("error is text")
            .contains("manifest not found"));
    }

    #[tokio::test]
    async fn fn_graph_returns_manifest_functions() {
        let path = write_sample_manifest();
        let app = router(config(path.clone(), InvokeMode::Simulate));
        let response = call(
            app,
            Request::builder()
                .uri("/api/fn-graph.json")
                .body(Body::empty())
                .expect("valid request"),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&body_text(response).await).expect("valid JSON");
        assert_eq!(
            body["functions"].as_array().expect("function array").len(),
            1
        );
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn simulate_invocation_builds_a_trace() {
        let path = write_sample_manifest();
        let app = router(config(path.clone(), InvokeMode::Simulate));
        let response = call(app, invoke_request("echo-fn", json!({ "x": 7 }))).await;

        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&body_text(response).await).expect("valid JSON");
        assert_eq!(body["ok"], true);
        assert_eq!(body["fnId"], "echo-fn");
        assert_eq!(body["trace"]["step-1"]["fnId"], "echo-fn");
        assert_eq!(body["trace"]["step-1"]["stepId"], "echo-fn:step-1");
        assert_eq!(body["trace"]["step-1"]["inputIds"][0], "echo-fn:input:x");
        assert_eq!(body["trace"]["step-1"]["status"], "simulated");
        assert_eq!(body["trace"]["step-1"]["output"], "value");
        assert_eq!(body["trace"]["step-2"]["status"], "simulated");
        assert_eq!(body["trace"]["step-2"]["output"], "result");
        assert_eq!(body["data"]["simulated"], true);
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn unknown_fn_id_returns_an_error() {
        let path = write_sample_manifest();
        let app = router(config(path.clone(), InvokeMode::Simulate));
        let response = call(app, invoke_request("no-such-fn", json!({ "x": 7 }))).await;

        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&body_text(response).await).expect("valid JSON");
        assert_eq!(body["ok"], false);
        assert!(body["error"]
            .as_str()
            .expect("error is text")
            .contains("no-such-fn"));
        let _ = std::fs::remove_file(&path);
    }

    /// Returns the major version reported by a Node executable, if it answers.
    fn node_major_version(node: &std::ffi::OsStr) -> Option<u32> {
        let output = Command::new(node).arg("--version").output().ok()?;
        let text = String::from_utf8_lossy(&output.stdout);
        text.trim()
            .trim_start_matches('v')
            .split('.')
            .next()?
            .parse()
            .ok()
    }

    /// Reports whether the default Node or `FNSCOPE_NODE` is new enough for these tests.
    fn node_is_available() -> bool {
        let major = node_major_version(std::ffi::OsStr::new("node")).unwrap_or(0);
        if major >= 22 {
            return true;
        }
        match std::env::var_os("FNSCOPE_NODE") {
            Some(value) if !value.is_empty() => {
                if node_major_version(&value).unwrap_or(0) >= 22 {
                    true
                } else {
                    eprintln!("SKIP node-mode test: FNSCOPE_NODE points to Node < 22");
                    false
                }
            }
            _ => {
                eprintln!("SKIP node-mode test: Node < 22 and FNSCOPE_NODE unset");
                false
            }
        }
    }

    /// Reports whether a pid is still present, used to prove a group kill reached descendants.
    #[cfg(target_os = "linux")]
    fn process_exists(pid: i32) -> bool {
        Path::new(&format!("/proc/{pid}")).exists()
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn timed_out_process_tree_is_killed() {
        let dir =
            std::env::temp_dir().join(format!("fnscope-kill-{}-{}", std::process::id(), stamp()));
        std::fs::create_dir_all(&dir).expect("scratch dir must be creatable");
        let shell_pid_path = dir.join("shell.pid");
        let child_pid_path = dir.join("child.pid");

        let mut command = Command::new("sh");
        command.arg("-c").arg(format!(
            "echo $$ > '{}'; sleep 30 & echo $! > '{}'; wait",
            shell_pid_path.display(),
            child_pid_path.display()
        ));

        let started = Instant::now();
        let limits = runner::RunLimits {
            timeout: Duration::from_millis(700),
            ..runner::RunLimits::default()
        };
        let error = runner::execute_bounded(command, &limits)
            .expect_err("a 30-second tree must hit the 700ms deadline");
        assert!(
            error.contains("did not finish") && error.contains("process tree was killed"),
            "unexpected timeout error: {error}"
        );
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "the timeout path must stay bounded"
        );

        let shell_pid: i32 = std::fs::read_to_string(&shell_pid_path)
            .expect("shell pid file")
            .trim()
            .parse()
            .expect("numeric shell pid");
        let child_pid: i32 = std::fs::read_to_string(&child_pid_path)
            .expect("child pid file")
            .trim()
            .parse()
            .expect("numeric child pid");

        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline && (process_exists(shell_pid) || process_exists(child_pid))
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            !process_exists(shell_pid),
            "group leader {shell_pid} survived the timeout"
        );
        assert!(
            !process_exists(child_pid),
            "background child {child_pid} survived the group kill"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn node_invocation_runs_a_real_export() {
        if !node_is_available() {
            return;
        }

        let dir = std::env::current_dir()
            .expect("cwd")
            .join("target")
            .join(format!("fnscope-node-{}-{}", std::process::id(), stamp()));
        std::fs::create_dir_all(dir.parent().expect("target parent")).expect("target must exist");
        std::fs::create_dir_all(&dir).expect("scratch dir must be creatable");
        let module_path = dir.join("echo.mjs");
        std::fs::write(
            &module_path,
            "export function echo(args) { console.log('noise'); return { got: args.x }; }\n",
        )
        .expect("module must be writable");

        let graph = FnGraph {
            tool: "fnscope".to_owned(),
            schema_version: "1.0.0".to_owned(),
            generated_at: "2026-11-25T12:00:00Z".to_owned(),
            root_dir: dir.to_string_lossy().into_owned(),
            functions: vec![FnRecord {
                id: "echo-fn".to_owned(),
                name: "echo".to_owned(),
                module: "echo.mjs".to_owned(),
                file_path: "echo.mjs".to_owned(),
                line: 1,
                ast_hash: format!("sha256:{}", "a".repeat(64)),
                runtime: "node24".to_owned(),
                purity: Purity::Pure,
                timeout_ms: 1000,
                description: String::new(),
                returns: ReturnShape {
                    type_: "object".to_owned(),
                    fields: Vec::new(),
                },
                steps: vec![Step {
                    input_ids: Vec::new(),
                    id: "step-1".to_owned(),
                    kind: StepKind::Transform,
                    title: "echo input".to_owned(),
                    code: "return { got: args.x }".to_owned(),
                    output: "result".to_owned(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
        };
        let manifest_path = dir.join("fn-graph.json");
        std::fs::write(
            &manifest_path,
            serde_json::to_vec(&graph).expect("graph serializes"),
        )
        .expect("manifest must be writable");

        let app = router(config(manifest_path.clone(), InvokeMode::Node));
        let response = call(app, invoke_request("echo-fn", json!({ "x": 42 }))).await;

        assert_eq!(response.status(), StatusCode::OK);
        let text = body_text(response).await;
        let body: Value = serde_json::from_str(&text).expect("valid JSON");
        assert_eq!(body["ok"], true, "response: {text}");
        assert_eq!(body["data"]["got"].as_i64(), Some(42), "response: {text}");
        assert!(
            !body["trace"].as_object().expect("trace object").is_empty(),
            "response: {text}"
        );
        assert!(
            body["trace"]["stdout"]["output"]
                .as_str()
                .unwrap_or_default()
                .contains("noise"),
            "console output must be captured: {text}"
        );

        let _ = std::fs::remove_file(&manifest_path);
        let _ = std::fs::remove_file(&module_path);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Reports whether a Python 3 interpreter is reachable for the live tests.
    fn python_is_available() -> bool {
        let python = std::env::var_os("FNSCOPE_PYTHON")
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| std::ffi::OsString::from("python3"));
        match Command::new(&python)
            .arg("-c")
            .arg("import sys; raise SystemExit(0 if sys.version_info[0] == 3 else 1)")
            .output()
        {
            Ok(output) if output.status.success() => true,
            _ => {
                eprintln!("SKIP python-mode test: no Python 3 (set FNSCOPE_PYTHON)");
                false
            }
        }
    }

    /// Writes a one-function manifest that points at a fixture Python module.
    fn write_python_manifest(function: &str, file: &str, params: &[&str]) -> (PathBuf, PathBuf) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/python_runner")
            .canonicalize()
            .expect("python fixture must exist");
        let dir = std::env::current_dir()
            .expect("cwd")
            .join("target")
            .join(format!("fnscope-python-{}-{}", std::process::id(), stamp()));
        std::fs::create_dir_all(dir.parent().expect("target parent")).expect("target must exist");
        std::fs::create_dir_all(&dir).expect("scratch dir must be creatable");

        let graph = FnGraph {
            tool: "fnscope".to_owned(),
            schema_version: "1.0.0".to_owned(),
            generated_at: "2026-12-06T12:00:00Z".to_owned(),
            root_dir: root.to_string_lossy().into_owned(),
            functions: vec![FnRecord {
                id: format!("{function}-fn"),
                name: function.to_owned(),
                module: file.to_owned(),
                file_path: file.to_owned(),
                line: 1,
                ast_hash: format!("sha256:{}", "b".repeat(64)),
                runtime: "python3".to_owned(),
                purity: Purity::Pure,
                timeout_ms: 5000,
                parameters: params
                    .iter()
                    .map(|name| Parameter {
                        input_id: String::new(),
                        name: (*name).to_owned(),
                        type_: "any".to_owned(),
                        required: true,
                        default_value: None,
                        description: String::new(),
                    })
                    .collect(),
                ..Default::default()
            }],
        };
        let manifest_path = dir.join("fn-graph.json");
        std::fs::write(
            &manifest_path,
            serde_json::to_vec(&graph).expect("graph serializes"),
        )
        .expect("manifest must be writable");
        (dir, manifest_path)
    }

    #[tokio::test]
    async fn python_invocation_runs_a_real_function() {
        if !python_is_available() {
            return;
        }
        let (dir, manifest) = write_python_manifest("add", "runner_app.py", &["a", "b"]);
        let app = router(config(manifest, InvokeMode::Python));
        let response = call(app, invoke_request("add-fn", json!({ "a": 2, "b": 5 }))).await;

        assert_eq!(response.status(), StatusCode::OK);
        let text = body_text(response).await;
        let body: Value = serde_json::from_str(&text).expect("valid JSON");
        assert_eq!(body["ok"], true, "response: {text}");
        assert_eq!(body["data"].as_i64(), Some(7), "response: {text}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn python_receiver_arguments_run_a_stateful_method() {
        if !python_is_available() {
            return;
        }
        let (dir, manifest) = write_python_manifest("scale", "runner_app.py", &["value"]);
        let app = router(config(manifest, InvokeMode::Python));
        let response = call(
            app,
            invoke_request_with_receiver(
                "scale-fn",
                json!({ "value": 4 }),
                "NeedsFactor",
                json!({ "factor": 3 }),
            ),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let text = body_text(response).await;
        let body: Value = serde_json::from_str(&text).expect("valid JSON");
        assert_eq!(body["ok"], true, "response: {text}");
        assert_eq!(body["data"].as_i64(), Some(12), "response: {text}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn python_missing_dependency_falls_back_with_the_package_name() {
        if !python_is_available() {
            return;
        }
        let (dir, manifest) = write_python_manifest("f", "missing_dep.py", &[]);
        let app = router(config(manifest, InvokeMode::Python));
        let response = call(app, invoke_request("f-fn", json!({}))).await;

        assert_eq!(response.status(), StatusCode::OK);
        let text = body_text(response).await;
        let body: Value = serde_json::from_str(&text).expect("valid JSON");
        assert_eq!(body["ok"], true, "the simulated trace must survive: {text}");
        let error = body["error"].as_str().unwrap_or_default();
        assert!(
            error.contains("Live Python unavailable")
                && error.contains("module 'missing_dep' imports 'fnscope_missing_dependency_xyz'"),
            "unexpected fallback: {text}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn output_cap_kills_a_noisy_process() {
        let mut command = Command::new("sh");
        command
            .arg("-c")
            .arg("while true; do printf x; done")
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let limits = runner::RunLimits {
            timeout: Duration::from_secs(5),
            max_output_bytes: 1024,
            ..runner::RunLimits::default()
        };
        let error = runner::execute_bounded(command, &limits)
            .expect_err("an unbounded writer must hit the output cap");
        assert!(
            error.contains("wrote more than 1024 bytes"),
            "unexpected cap error: {error}"
        );
        assert!(error.contains("Partial output saved to"), "{error}");
        if let Some(path) = error
            .split("Partial output saved to ")
            .nth(1)
            .and_then(|rest| rest.split(" (use workspace").next())
        {
            let _ = std::fs::remove_file(path);
            if let Some(parent) = std::path::Path::new(path).parent() {
                let _ = std::fs::remove_dir(parent);
            }
        }
    }

    /// Records every prompt so a test can prove what context reached the model.
    struct MockAssistant {
        prompts: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl assistant::AssistantBackend for MockAssistant {
        fn answer(
            &self,
            _system: &str,
            _history: &[assistant::AssistantMessage],
            prompt: &str,
            _image: Option<&str>,
        ) -> Result<String, String> {
            self.prompts
                .lock()
                .expect("prompt log")
                .push(prompt.to_owned());
            Ok("The selected function reads its input and returns a value.".to_owned())
        }
    }

    /// Records the history layers so a test can prove the archive replaced browser history.
    struct HistoryMockAssistant {
        histories: std::sync::Arc<std::sync::Mutex<Vec<Vec<assistant::AssistantMessage>>>>,
        calls: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    }

    impl assistant::AssistantBackend for HistoryMockAssistant {
        fn answer(
            &self,
            _system: &str,
            history: &[assistant::AssistantMessage],
            _prompt: &str,
            _image: Option<&str>,
        ) -> Result<String, String> {
            self.histories
                .lock()
                .expect("history log")
                .push(history.to_vec());
            let call = self
                .calls
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Ok(format!("archive answer {call}"))
        }
    }

    /// Returns plain prose for the scope-level route test.
    struct ActionMockAssistant {
        prompts: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl assistant::AssistantBackend for ActionMockAssistant {
        fn answer(
            &self,
            _system: &str,
            _history: &[assistant::AssistantMessage],
            prompt: &str,
            _image: Option<&str>,
        ) -> Result<String, String> {
            self.prompts
                .lock()
                .expect("prompt log")
                .push(prompt.to_owned());
            Ok("Creating the schema.".to_owned())
        }
    }

    /// Fails every call so the archive can prove the interrupted status.
    struct FailingMockAssistant;

    impl assistant::AssistantBackend for FailingMockAssistant {
        fn answer(
            &self,
            _system: &str,
            _history: &[assistant::AssistantMessage],
            _prompt: &str,
            _image: Option<&str>,
        ) -> Result<String, String> {
            Err("provider is down".to_owned())
        }
    }

    /// Records the image that reached the backend, or `None` for a text turn.
    struct ImageMockAssistant {
        seen: std::sync::Arc<std::sync::Mutex<Vec<Option<String>>>>,
    }

    impl assistant::AssistantBackend for ImageMockAssistant {
        fn answer(
            &self,
            _system: &str,
            _history: &[assistant::AssistantMessage],
            _prompt: &str,
            image: Option<&str>,
        ) -> Result<String, String> {
            self.seen
                .lock()
                .expect("image log")
                .push(image.map(str::to_owned));
            Ok("I can see the viewport.".to_owned())
        }
    }

    /// Temporary AI config path so tests never touch the developer's real file.
    fn unique_ai_path() -> PathBuf {
        static NEXT_AI_PATH: std::sync::atomic::AtomicUsize =
            std::sync::atomic::AtomicUsize::new(0);
        std::env::temp_dir().join(format!(
            "fnscope-ai-test-{}-{}-{}.json",
            std::process::id(),
            stamp(),
            NEXT_AI_PATH.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ))
    }

    /// Builds a router whose assistant uses the supplied mock backend.
    fn assistant_router(
        manifest: PathBuf,
        backend: Option<Arc<dyn assistant::AssistantBackend>>,
    ) -> Router {
        assistant_router_with_ai(manifest, backend, unique_ai_path())
    }

    /// Builds a router with an explicit AI config path for settings tests.
    fn assistant_router_with_ai(
        manifest: PathBuf,
        backend: Option<Arc<dyn assistant::AssistantBackend>>,
        ai_path: PathBuf,
    ) -> Router {
        let config = workspace::WorkspaceConfig::single(
            manifest,
            "127.0.0.1:0".parse().expect("valid socket address"),
            InvokeMode::Simulate,
        );
        let mut state = AppState::new(config);
        state.engines.apply_preference("builtin");
        state.ai_config_path = ai_path;
        state.ai = RwLock::new(load_ai_runtime(&state.ai_config_path));
        if let Some(backend) = backend {
            state
                .ai
                .get_mut()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .backend = Some(backend);
        }
        build_router(Arc::new(state))
    }

    /// Builds a store-backed assistant router plus the canonical root and its temp dir.
    fn assistant_store_state(
        backend: Option<Arc<dyn assistant::AssistantBackend>>,
    ) -> (Arc<AppState>, String, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "fnscope-assistant-store-{}-{}",
            std::process::id(),
            stamp()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let project = dir.join("project");
        std::fs::create_dir_all(&project).expect("temp project");
        let manifest = write_assistant_manifest();
        let graph: FnGraph = serde_json::from_slice(
            &std::fs::read(&manifest).expect("read sample assistant manifest"),
        )
        .expect("sample assistant graph");
        let _ = std::fs::remove_file(&manifest);
        let store = fnscope_store::Store::open(dir.join("fnscope.db")).expect("open store");
        let summary = store
            .upsert_graph(&project, "project", "Demo", "", &graph)
            .expect("store graph");
        drop(store);

        let config = workspace::WorkspaceConfig::single_store_labeled(
            dir.join("fnscope.db"),
            summary.root.clone(),
            project,
            "127.0.0.1:0".parse().expect("valid socket address"),
            InvokeMode::Simulate,
            "Demo".to_owned(),
            "project".to_owned(),
            String::new(),
        );
        let mut state = AppState::new(config);
        state.engines.apply_preference("builtin");
        state.ai_config_path = unique_ai_path();
        state.ai = RwLock::new(load_ai_runtime(&state.ai_config_path));
        if let Some(backend) = backend {
            state
                .ai
                .get_mut()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .backend = Some(backend);
        }
        (Arc::new(state), summary.root, dir)
    }

    fn assistant_store_router(
        backend: Option<Arc<dyn assistant::AssistantBackend>>,
    ) -> (Router, String, PathBuf) {
        let (state, root, dir) = assistant_store_state(backend);
        (build_router(state), root, dir)
    }

    /// Percent-encodes a query value so a Windows or Linux root both round-trip.
    fn encode_query(value: &str) -> String {
        let mut out = String::new();
        for byte in value.bytes() {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~' | b'/') {
                out.push(byte as char);
            } else {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
        out
    }

    /// Writes a small graph with a selected function, one caller and one unrelated function.
    fn write_assistant_manifest() -> PathBuf {
        let graph = FnGraph {
            tool: "fnscope".to_owned(),
            schema_version: "1.0.0".to_owned(),
            generated_at: "2026-12-03T10:00:00Z".to_owned(),
            root_dir: ".".to_owned(),
            functions: vec![
                FnRecord {
                    id: "target".to_owned(),
                    name: "target".to_owned(),
                    module: "src/target.ts".to_owned(),
                    file_path: "src/target.ts".to_owned(),
                    line: 10,
                    ast_hash: format!("sha256:{}", "b".repeat(64)),
                    description: "The selected function.".to_owned(),
                    source_code: "export function target(x: number): number { return x + 1; }"
                        .to_owned(),
                    parameters: vec![Parameter {
                        input_id: String::new(),
                        name: "x".to_owned(),
                        type_: "number".to_owned(),
                        required: true,
                        default_value: None,
                        description: String::new(),
                    }],
                    returns: ReturnShape {
                        type_: "number".to_owned(),
                        fields: Vec::new(),
                    },
                    called_by: vec![fnscope_model::CallerRef {
                        fn_id: Some("caller".to_owned()),
                        name: "caller".to_owned(),
                        module: "src/caller.ts".to_owned(),
                        call_site: "src/caller.ts:3".to_owned(),
                    }],
                    steps: vec![Step {
                        input_ids: Vec::new(),
                        id: "step-1".to_owned(),
                        kind: StepKind::Return,
                        title: "Return x + 1".to_owned(),
                        code: "return x + 1;".to_owned(),
                        output: "number".to_owned(),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                FnRecord {
                    id: "caller".to_owned(),
                    name: "caller".to_owned(),
                    module: "src/caller.ts".to_owned(),
                    file_path: "src/caller.ts".to_owned(),
                    line: 1,
                    ast_hash: format!("sha256:{}", "c".repeat(64)),
                    source_code: "export function caller() { return target(1); }".to_owned(),
                    returns: ReturnShape {
                        type_: "number".to_owned(),
                        fields: Vec::new(),
                    },
                    ..Default::default()
                },
                FnRecord {
                    id: "unrelated".to_owned(),
                    name: "unrelated".to_owned(),
                    module: "src/unrelated.ts".to_owned(),
                    file_path: "src/unrelated.ts".to_owned(),
                    line: 1,
                    ast_hash: format!("sha256:{}", "d".repeat(64)),
                    source_code: "export function unrelated() { return 0; }".to_owned(),
                    ..Default::default()
                },
            ],
        };
        let path = std::env::temp_dir().join(format!(
            "fnscope-assistant-{}-{}.json",
            std::process::id(),
            stamp()
        ));
        std::fs::write(&path, serde_json::to_vec(&graph).expect("graph serializes"))
            .expect("temp manifest must be writable");
        path
    }

    /// Posts one agent-loop assistant turn (optionally carrying an inbox delivery).
    fn assistant_loop_request(uri: &str, question: &str, delivery: Option<&str>) -> Request<Body> {
        let mut body = json!({
            "fnId": "target",
            "question": question,
            "include": [],
            "agentLoop": true,
            "mode": "build",
            "access": "full",
        });
        if let Some(delivery) = delivery {
            body["delivery"] = json!(delivery);
        }
        Request::builder()
            .method("POST")
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .expect("valid assistant loop request")
    }

    /// Posts one assistant question to a route.
    fn assistant_request(
        uri: &str,
        fn_id: &str,
        question: &str,
        include: Vec<&str>,
    ) -> Request<Body> {
        Request::builder()
            .method("POST")
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({
                    "fnId": fn_id,
                    "question": question,
                    "include": include,
                })
                .to_string(),
            ))
            .expect("valid assistant request")
    }

    /// Posts one assistant question with a viewport image.
    fn assistant_request_with_image(uri: &str, fn_id: &str, image: &str) -> Request<Body> {
        Request::builder()
            .method("POST")
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({
                    "fnId": fn_id,
                    "question": "What is clipped here?",
                    "include": [],
                    "image": image,
                })
                .to_string(),
            ))
            .expect("valid assistant request")
    }

    /// Writes one effective model so the route can derive its vision capability.
    fn write_ai_model(path: &Path, model: &str) -> PathBuf {
        std::fs::write(
            path,
            serde_json::to_vec(&json!({
                "baseUrl": "http://127.0.0.1:9/v1",
                "model": model,
                "enrichScans": false,
            }))
            .expect("settings serialize"),
        )
        .expect("temporary AI config must be writable");
        path.to_path_buf()
    }

    #[tokio::test]
    async fn session_routes_list_the_tree_and_reject_read_only_prompts() {
        let (state, _root, dir) = assistant_store_state(None);
        let store = state.registry.store().expect("store");
        let project_scope = state.registry.scopes().first().expect("scope").id.clone();
        let child = store
            .register_agent_session(&fnscope_store::AgentSession {
                id: String::new(),
                project_scope_id: project_scope.clone(),
                session_kind: "subagent".to_owned(),
                parent_session_id: Some("parent".to_owned()),
                parent_action_id: Some("call-1".to_owned()),
                owner_key: Some("subagent:ses_child".to_owned()),
                engine_id: "opencode".to_owned(),
                external_session_id: Some("ses_child".to_owned()),
                event_scope_id: "s1.1".to_owned(),
                label: "Ledger drafts".to_owned(),
                interaction_mode: "read_only".to_owned(),
                model: None,
                thinking: None,
                status: "running".to_owned(),
                created_at: "2026-12-19T00:00:00Z".to_owned(),
                updated_at: "2026-12-19T00:00:00Z".to_owned(),
            })
            .expect("child session");
        let app = build_router(state);

        let listed = body_json(
            call(
                app.clone(),
                Request::builder()
                    .uri(format!("/api/scopes/{project_scope}/sessions"))
                    .body(Body::empty())
                    .expect("request"),
            )
            .await,
        )
        .await;
        let rows = listed["sessions"].as_array().expect("sessions");
        assert!(
            rows.iter()
                .any(|row| row["id"] == child.id.as_str() && row["interactionMode"] == "read_only"),
            "child row missing: {listed}"
        );

        let refused = call(
            app,
            Request::builder()
                .method("POST")
                .uri(format!("/api/scopes/{project_scope}/assistant"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "fnId": "",
                        "question": "steer the child",
                        "targetSessionId": child.id,
                    })
                    .to_string(),
                ))
                .expect("request"),
        )
        .await;
        assert_eq!(refused.status(), StatusCode::FORBIDDEN);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn assistant_answers_with_selected_source_and_callers_only() {
        let path = write_assistant_manifest();
        let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
        let app = assistant_router(
            path.clone(),
            Some(Arc::new(MockAssistant {
                prompts: Arc::clone(&prompts),
            })),
        );
        let response = call(
            app,
            assistant_request("/api/assistant", "target", "What does it do?", Vec::new()),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&body_text(response).await).expect("valid JSON");
        assert_eq!(body["ok"], true);
        assert_eq!(
            body["answer"],
            "The selected function reads its input and returns a value."
        );
        assert_eq!(body["context"]["sourceIncluded"], true);
        assert_eq!(body["context"]["callers"], 1);
        assert_eq!(body["context"]["callees"], 0);
        assert_eq!(body["context"]["included"], 0);

        let prompt = prompts.lock().expect("prompt log").join("\n");
        assert!(prompt.contains("export function target"));
        assert!(prompt.contains("Callers (colors):"));
        assert!(prompt.contains("caller"));
        assert!(prompt.contains("Question: What does it do?"));
        assert!(!prompt.contains("export function caller"));
        assert!(!prompt.contains("unrelated"));
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn assistant_allows_a_scope_level_turn_without_legacy_actions() {
        let path = write_assistant_manifest();
        let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
        let app = assistant_router(
            path.clone(),
            Some(Arc::new(ActionMockAssistant {
                prompts: Arc::clone(&prompts),
            })),
        );
        let response = call(
            app,
            assistant_request("/api/assistant", "", "Create a User schema", Vec::new()),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&body_text(response).await).expect("valid JSON");
        assert_eq!(body["ok"], true);
        assert_eq!(body["answer"], "Creating the schema.");
        assert_eq!(body["context"]["scopeOnly"], true);
        assert_eq!(body["context"]["fnId"], "");
        assert_eq!(body["context"]["name"], "Default");
        assert!(body.get("actions").is_none());

        let prompt = prompts.lock().expect("prompt log").join("\n");
        assert!(prompt.contains("No function is selected"));
        assert!(prompt.contains("Question: Create a User schema"));
        assert!(!prompt.contains("fnscope-actions"));
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn a_text_only_model_rejects_an_image_before_the_backend_runs() {
        let path = write_assistant_manifest();
        let ai_path = write_ai_model(&unique_ai_path(), "text-only-model");
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let app = assistant_router_with_ai(
            path.clone(),
            Some(Arc::new(ImageMockAssistant {
                seen: Arc::clone(&seen),
            })),
            ai_path.clone(),
        );
        let response = call(
            app,
            assistant_request_with_image("/api/assistant", "target", "data:image/jpeg;base64,AAAA"),
        )
        .await;

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let body: Value = serde_json::from_str(&body_text(response).await).expect("valid JSON");
        assert!(body["error"]
            .as_str()
            .is_some_and(|error| error.contains("does not accept images")));
        assert!(seen.lock().expect("image log").is_empty());
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&ai_path);
    }

    #[tokio::test]
    async fn a_vision_model_receives_the_validated_image_once() {
        let path = write_assistant_manifest();
        let ai_path = write_ai_model(&unique_ai_path(), "gpt-4o-mini");
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let app = assistant_router_with_ai(
            path.clone(),
            Some(Arc::new(ImageMockAssistant {
                seen: Arc::clone(&seen),
            })),
            ai_path.clone(),
        );
        let image = "data:image/jpeg;base64,BBBB";
        let response = call(
            app,
            assistant_request_with_image("/api/assistant", "target", image),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&body_text(response).await).expect("valid JSON");
        assert_eq!(body["ok"], true);
        let logged = seen.lock().expect("image log");
        assert_eq!(logged.len(), 1);
        assert_eq!(logged[0].as_deref(), Some(image));
        drop(logged);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&ai_path);
    }

    #[tokio::test]
    async fn assistant_can_include_a_direct_neighbour_source() {
        let path = write_assistant_manifest();
        let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
        let app = assistant_router(
            path.clone(),
            Some(Arc::new(MockAssistant {
                prompts: Arc::clone(&prompts),
            })),
        );
        let response = call(
            app,
            assistant_request(
                "/api/scopes/default/assistant",
                "target",
                "Show me the caller",
                vec!["caller"],
            ),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = serde_json::from_str(&body_text(response).await).expect("valid JSON");
        assert_eq!(body["context"]["included"], 1);
        let prompt = prompts.lock().expect("prompt log").join("\n");
        assert!(prompt.contains("Requested neighbour records"));
        assert!(prompt.contains("export function caller"));
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn assistant_rejects_a_malformed_screen_snapshot() {
        let path = write_assistant_manifest();
        let app = assistant_router(
            path,
            Some(Arc::new(MockAssistant {
                prompts: Arc::new(std::sync::Mutex::new(Vec::new())),
            })),
        );
        let response = call(
            app,
            Request::builder()
                .method("POST")
                .uri("/api/assistant")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "fnId": "target",
                        "question": "What changed?",
                        "include": [],
                        "screenSnapshot": {
                            "view": "node",
                            "theme": "neon",
                            "inspectorOpen": false,
                            "hasBlueprint": false,
                            "scope": { "level": "project" },
                            "selection": {
                                "nodeIds": [],
                                "edgeIds": [],
                                "draftSelectedIds": [],
                                "schemaSelectedIds": []
                            },
                            "draftSelectedIds": [],
                            "schemaSelectedIds": [],
                            "panels": {
                                "assistant": { "open": false, "mode": "docked" },
                                "terminal": { "open": false, "mode": "docked" },
                                "inspector": { "open": false, "mode": "docked" },
                                "diff": { "open": false, "mode": "docked" },
                                "breadcrumbs": { "open": false, "mode": "docked" }
                            },
                            "terminal": { "open": false, "tab": "pty", "sessionId": null },
                            "invokeMode": "live"
                        }
                    })
                    .to_string(),
                ))
                .expect("request"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[tokio::test]
    async fn assistant_without_a_backend_reports_a_setup_state() {
        let path = write_assistant_manifest();
        let app = assistant_router(path.clone(), None);
        let response = call(
            app,
            assistant_request("/api/assistant", "target", "What does it do?", Vec::new()),
        )
        .await;

        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body: Value = serde_json::from_str(&body_text(response).await).expect("valid JSON");
        assert_eq!(body["ok"], false);
        assert!(body["error"]
            .as_str()
            .expect("error text")
            .contains("not configured"));
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn assistant_rejects_unknown_functions_and_empty_questions() {
        let path = write_assistant_manifest();
        let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
        let app = assistant_router(
            path.clone(),
            Some(Arc::new(MockAssistant {
                prompts: Arc::clone(&prompts),
            })),
        );
        let unknown = call(
            app.clone(),
            assistant_request("/api/assistant", "missing", "What is this?", Vec::new()),
        )
        .await;
        assert_eq!(unknown.status(), StatusCode::BAD_REQUEST);
        let empty = call(
            app,
            assistant_request("/api/assistant", "target", "   ", Vec::new()),
        )
        .await;
        assert_eq!(empty.status(), StatusCode::BAD_REQUEST);
        assert!(prompts.lock().expect("prompt log").is_empty());
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn health_reports_whether_the_assistant_is_configured() {
        let path = write_assistant_manifest();
        let without = assistant_router(path.clone(), None);
        let body: Value = serde_json::from_str(
            &body_text(
                call(
                    without,
                    Request::builder()
                        .uri("/api/health")
                        .body(Body::empty())
                        .expect("valid request"),
                )
                .await,
            )
            .await,
        )
        .expect("valid JSON");
        assert_eq!(body["assistant"]["configured"], false);

        let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
        let with = assistant_router(path.clone(), Some(Arc::new(MockAssistant { prompts })));
        let body: Value = serde_json::from_str(
            &body_text(
                call(
                    with,
                    Request::builder()
                        .uri("/api/health")
                        .body(Body::empty())
                        .expect("valid request"),
                )
                .await,
            )
            .await,
        )
        .expect("valid JSON");
        assert_eq!(body["assistant"]["configured"], true);
        let _ = std::fs::remove_file(&path);
    }

    /// Builds a JSON request for the AI setup routes.
    fn ai_request(method: &str, uri: &str, body: Value) -> Request<Body> {
        Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .expect("valid AI request")
    }

    #[tokio::test]
    async fn ai_settings_save_masks_the_key_and_applies_immediately() {
        let manifest = write_assistant_manifest();
        let path = unique_ai_path();
        let app = assistant_router_with_ai(manifest.clone(), None, path.clone());

        let response = call(
            app.clone(),
            ai_request(
                "PUT",
                "/api/ai/settings",
                json!({
                    "baseUrl": "http://127.0.0.1:4320/v1",
                    "model": "mock-model",
                    "apiKey": "sk-test-1234",
                    "enrichScans": true,
                }),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let text = body_text(response).await;
        assert!(!text.contains("sk-test-1234"), "key leaked: {text}");
        let body: Value = serde_json::from_str(&text).expect("valid JSON");
        assert_eq!(body["configured"], true);
        assert_eq!(body["source"], "saved");
        assert_eq!(body["apiKeySet"], true);
        assert_eq!(body["apiKeyHint"], "…1234");
        assert_eq!(body["enrichScans"], true);
        assert!(path.exists());

        let health: Value = serde_json::from_str(
            &body_text(
                call(
                    app.clone(),
                    Request::builder()
                        .uri("/api/health")
                        .body(Body::empty())
                        .expect("valid request"),
                )
                .await,
            )
            .await,
        )
        .expect("valid JSON");
        assert_eq!(health["assistant"]["configured"], true);

        let view: Value = serde_json::from_str(
            &body_text(
                call(
                    app,
                    Request::builder()
                        .uri("/api/ai/settings")
                        .body(Body::empty())
                        .expect("valid request"),
                )
                .await,
            )
            .await,
        )
        .expect("valid JSON");
        assert_eq!(view["model"], "mock-model");
        assert!(!view.to_string().contains("sk-test-1234"));
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&manifest);
    }

    #[tokio::test]
    async fn ai_settings_reset_returns_to_unsaved_state() {
        let manifest = write_assistant_manifest();
        let path = unique_ai_path();
        let app = assistant_router_with_ai(manifest.clone(), None, path.clone());
        let saved = call(
            app.clone(),
            ai_request(
                "PUT",
                "/api/ai/settings",
                json!({
                    "baseUrl": "https://api.example.com/v1",
                    "model": "m",
                    "apiKey": "sk-secret",
                }),
            ),
        )
        .await;
        assert_eq!(saved.status(), StatusCode::OK);
        assert!(path.exists());

        let removed = call(app, ai_request("DELETE", "/api/ai/settings", json!({}))).await;
        assert_eq!(removed.status(), StatusCode::OK);
        assert!(!path.exists());
        let body: Value = serde_json::from_str(&body_text(removed).await).expect("valid JSON");
        assert_ne!(body["source"], "saved");
        let _ = std::fs::remove_file(&manifest);
    }

    #[tokio::test]
    async fn ai_settings_rejects_bad_url_and_reports_unconfigured_test() {
        let manifest = write_assistant_manifest();
        let path = unique_ai_path();
        let app = assistant_router_with_ai(manifest.clone(), None, path.clone());

        let bad = call(
            app.clone(),
            ai_request(
                "PUT",
                "/api/ai/settings",
                json!({ "baseUrl": "file:///etc/passwd", "model": "m" }),
            ),
        )
        .await;
        assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
        assert!(!path.exists(), "invalid settings must not be written");

        let remote = call(
            app.clone(),
            ai_request(
                "PUT",
                "/api/ai/settings",
                json!({ "baseUrl": "https://api.example.com/v1", "model": "m" }),
            ),
        )
        .await;
        let body: Value = serde_json::from_str(&body_text(remote).await).expect("valid JSON");
        assert_eq!(body["configured"], false);

        let tested = call(app, ai_request("POST", "/api/ai/test", json!({}))).await;
        assert_eq!(tested.status(), StatusCode::SERVICE_UNAVAILABLE);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&manifest);
    }

    #[tokio::test]
    async fn ai_settings_blank_key_keeps_existing_and_clear_removes_it() {
        let manifest = write_assistant_manifest();
        let path = unique_ai_path();
        let app = assistant_router_with_ai(manifest.clone(), None, path.clone());
        let first = call(
            app.clone(),
            ai_request(
                "PUT",
                "/api/ai/settings",
                json!({
                    "baseUrl": "https://api.example.com/v1",
                    "model": "m",
                    "apiKey": "sk-keep-5678",
                }),
            ),
        )
        .await;
        assert_eq!(first.status(), StatusCode::OK);

        let kept = call(
            app.clone(),
            ai_request(
                "PUT",
                "/api/ai/settings",
                json!({
                    "baseUrl": "https://api.example.com/v1",
                    "model": "m2",
                    "apiKey": "",
                }),
            ),
        )
        .await;
        let body: Value = serde_json::from_str(&body_text(kept).await).expect("valid JSON");
        assert_eq!(body["apiKeySet"], true);
        assert_eq!(body["apiKeyHint"], "…5678");

        let cleared = call(
            app,
            ai_request(
                "PUT",
                "/api/ai/settings",
                json!({
                    "baseUrl": "https://api.example.com/v1",
                    "model": "m2",
                    "clearApiKey": true,
                }),
            ),
        )
        .await;
        let body: Value = serde_json::from_str(&body_text(cleared).await).expect("valid JSON");
        assert_eq!(body["apiKeySet"], false);
        assert_eq!(body["configured"], false);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&manifest);
    }

    #[tokio::test]
    async fn ai_profiles_crud_activate_and_mask_keys() {
        let manifest = write_assistant_manifest();
        let path = unique_ai_path();
        let app = assistant_router_with_ai(manifest.clone(), None, path.clone());

        let created = call(
            app.clone(),
            ai_request(
                "POST",
                "/api/ai/profiles",
                json!({
                    "name": "Local Ollama",
                    "baseUrl": "http://127.0.0.1:11434/v1",
                    "apiKey": "sk-profile-9876",
                    "model": "qwen2.5-coder",
                    "models": ["qwen2.5-coder", "llama3.2"],
                    "activate": true,
                }),
            ),
        )
        .await;
        assert_eq!(created.status(), StatusCode::CREATED);
        let created_text = body_text(created).await;
        assert!(!created_text.contains("sk-profile-9876"));
        let created_body: Value = serde_json::from_str(&created_text).expect("valid JSON");
        let id = created_body["profile"]["id"]
            .as_str()
            .expect("profile id")
            .to_owned();
        assert_eq!(created_body["profile"]["active"], true);
        assert_eq!(created_body["profile"]["apiKeyHint"], "…9876");
        assert_eq!(created_body["settings"]["activeProfileId"], id);
        assert_eq!(created_body["settings"]["model"], "qwen2.5-coder");

        let listed = call(
            app.clone(),
            ai_request("GET", "/api/ai/profiles", json!({})),
        )
        .await;
        assert_eq!(listed.status(), StatusCode::OK);
        let listed_body: Value =
            serde_json::from_str(&body_text(listed).await).expect("valid JSON");
        assert_eq!(listed_body["activeProfileId"], id);
        assert_eq!(
            listed_body["profiles"].as_array().expect("profiles").len(),
            1
        );

        let activated = call(
            app.clone(),
            ai_request(
                "POST",
                &format!("/api/ai/profiles/{id}/activate"),
                json!({ "model": "llama3.2" }),
            ),
        )
        .await;
        assert_eq!(activated.status(), StatusCode::OK);
        let activated_body: Value =
            serde_json::from_str(&body_text(activated).await).expect("valid JSON");
        assert_eq!(activated_body["model"], "llama3.2");

        let bad_delete = call(
            app.clone(),
            ai_request("DELETE", "/api/ai/profiles/missing", json!({})),
        )
        .await;
        assert_eq!(bad_delete.status(), StatusCode::NOT_FOUND);

        let deleted = call(
            app,
            ai_request("DELETE", &format!("/api/ai/profiles/{id}"), json!({})),
        )
        .await;
        assert_eq!(deleted.status(), StatusCode::OK);
        let deleted_body: Value =
            serde_json::from_str(&body_text(deleted).await).expect("valid JSON");
        assert_eq!(deleted_body["activeProfileId"], "");
        assert_eq!(
            deleted_body["profiles"].as_array().expect("profiles").len(),
            0
        );

        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&manifest);
    }

    #[tokio::test]
    async fn node_invocation_passes_a_scalar_parameter_by_name() {
        if !node_is_available() {
            return;
        }

        let dir = std::env::current_dir()
            .expect("cwd")
            .join("target")
            .join(format!(
                "fnscope-node-scalar-{}-{}",
                std::process::id(),
                stamp()
            ));
        std::fs::create_dir_all(dir.parent().expect("target parent")).expect("target must exist");
        std::fs::create_dir_all(&dir).expect("scratch dir must be creatable");
        let module_path = dir.join("shout.mjs");
        std::fs::write(
            &module_path,
            "export function shout(text) { return String(text).toUpperCase() }\n",
        )
        .expect("module must be writable");

        let graph = FnGraph {
            tool: "fnscope".to_owned(),
            schema_version: "1.0.0".to_owned(),
            generated_at: "2026-11-25T12:00:00Z".to_owned(),
            root_dir: dir.to_string_lossy().into_owned(),
            functions: vec![FnRecord {
                id: "shout-fn".to_owned(),
                name: "shout".to_owned(),
                module: "shout.mjs".to_owned(),
                file_path: "shout.mjs".to_owned(),
                ast_hash: format!("sha256:{}", "c".repeat(64)),
                parameters: vec![Parameter {
                    input_id: String::new(),
                    name: "text".to_owned(),
                    type_: "string".to_owned(),
                    required: true,
                    default_value: None,
                    description: String::new(),
                }],
                ..Default::default()
            }],
        };
        let manifest_path = dir.join("fn-graph.json");
        std::fs::write(
            &manifest_path,
            serde_json::to_vec(&graph).expect("graph serializes"),
        )
        .expect("manifest must be writable");

        let app = router(config(manifest_path.clone(), InvokeMode::Node));
        let response = call(app, invoke_request("shout-fn", json!({ "text": "hi" }))).await;

        assert_eq!(response.status(), StatusCode::OK);
        let text = body_text(response).await;
        let body: Value = serde_json::from_str(&text).expect("valid JSON");
        assert_eq!(body["ok"], true, "response: {text}");
        assert_eq!(body["data"].as_str(), Some("HI"), "response: {text}");

        let _ = std::fs::remove_file(&manifest_path);
        let _ = std::fs::remove_file(&module_path);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn open_workspace_scans_a_folder_and_registers_it() {
        let dir =
            std::env::temp_dir().join(format!("fnscope-open-{}-{}", std::process::id(), stamp()));
        std::fs::create_dir_all(&dir).expect("temp project must be creatable");
        std::fs::write(
            dir.join("hello.ts"),
            "export function hello(name: string) { return name; }\n",
        )
        .expect("source file must be writable");

        let config = workspace::WorkspaceConfig {
            scopes: Vec::new(),
            default_scope: DEFAULT_SCOPE.to_owned(),
            bind: "127.0.0.1:0".parse().expect("valid socket address"),
            invoke_mode: InvokeMode::Simulate,
            watch: false,
            db_path: Some(dir.join("fnscope.db")),
        };
        let app = workspace::workspace_router(config);
        let request = Request::builder()
            .method("POST")
            .uri("/api/workspace/open")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "path": dir.to_string_lossy() }).to_string(),
            ))
            .expect("valid open request");

        let response = call(app.clone(), request).await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_json(response).await;
        assert_eq!(body["ok"], true, "body: {body}");
        let scope_id = body["scopeId"]
            .as_str()
            .expect("a scope id is returned")
            .to_owned();
        assert!(scope_id.starts_with("project-"));

        let list = body_json(
            call(
                app.clone(),
                Request::builder()
                    .uri("/api/scopes")
                    .body(Body::empty())
                    .expect("valid list request"),
            )
            .await,
        )
        .await;
        assert_eq!(list["scopes"][0]["id"].as_str(), Some(scope_id.as_str()));
        assert_eq!(list["scopes"][0]["available"], true);
        assert_eq!(list["scopes"][0]["functionCount"], 1);

        let graph = body_json(
            call(
                app,
                Request::builder()
                    .uri(format!("/api/scopes/{scope_id}/fn-graph.json"))
                    .body(Body::empty())
                    .expect("valid graph request"),
            )
            .await,
        )
        .await;
        assert_eq!(graph["functions"][0]["name"], "hello");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Builds a `/api/workspace/blueprint` URI with a query-encoded local path.
    fn blueprint_uri(path: &Path) -> String {
        let encoded = path
            .to_string_lossy()
            .replace('\\', "/")
            .replace(' ', "%20");
        format!("/api/workspace/blueprint?path={encoded}")
    }

    /// Builds an empty store-backed workspace config rooted at a temp database.
    fn store_workspace_config(dir: &Path) -> workspace::WorkspaceConfig {
        workspace::WorkspaceConfig {
            scopes: Vec::new(),
            default_scope: DEFAULT_SCOPE.to_owned(),
            bind: "127.0.0.1:0".parse().expect("valid socket address"),
            invoke_mode: InvokeMode::Simulate,
            watch: false,
            db_path: Some(dir.join("fnscope.db")),
        }
    }

    #[tokio::test]
    async fn create_workspace_registers_an_empty_scope_and_returns_its_blueprint() {
        let dir =
            std::env::temp_dir().join(format!("fnscope-create-{}-{}", std::process::id(), stamp()));
        std::fs::create_dir_all(&dir).expect("temp dir must be creatable");

        let app = workspace::workspace_router(store_workspace_config(&dir));
        let target = dir.join("demo");
        let request = Request::builder()
            .method("POST")
            .uri("/api/workspace/create")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({
                    "path": target.to_string_lossy(),
                    "name": "demo",
                    "language": "TypeScript",
                    "framework": "NestJS",
                    "database": "PostgreSQL + Prisma",
                    "notes": "orders API",
                })
                .to_string(),
            ))
            .expect("valid create request");

        let response = call(app.clone(), request).await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_json(response).await;
        assert_eq!(body["ok"], true);
        let scope_id = body["scopeId"]
            .as_str()
            .expect("a scope id is returned")
            .to_owned();
        assert!(scope_id.starts_with("project-"));
        assert_eq!(body["project"]["language"], "TypeScript");
        assert!(target.is_dir(), "the project directory must be created");

        let list = body_json(
            call(
                app.clone(),
                Request::builder()
                    .uri("/api/scopes")
                    .body(Body::empty())
                    .expect("valid list request"),
            )
            .await,
        )
        .await;
        let scopes = list["scopes"].as_array().expect("scope array");
        assert_eq!(scopes.len(), 1);
        assert_eq!(scopes[0]["id"].as_str(), Some(scope_id.as_str()));
        assert_eq!(scopes[0]["functionCount"], 0);
        assert_eq!(scopes[0]["available"], true);
        assert_eq!(scopes[0]["blueprint"]["name"], "demo");
        assert_eq!(scopes[0]["blueprint"]["language"], "TypeScript");

        let blueprint = body_json(
            call(
                app.clone(),
                Request::builder()
                    .uri(format!("/api/scopes/{scope_id}/blueprint"))
                    .body(Body::empty())
                    .expect("valid blueprint request"),
            )
            .await,
        )
        .await;
        assert_eq!(blueprint["language"], "TypeScript");
        assert_eq!(blueprint["framework"], "NestJS");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn create_workspace_rejects_an_unsafe_name() {
        let dir = std::env::temp_dir().join(format!(
            "fnscope-create-bad-{}-{}",
            std::process::id(),
            stamp()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir must be creatable");

        let app = workspace::workspace_router(store_workspace_config(&dir));
        for name in ["../escape", "a/b", ".."] {
            let request = Request::builder()
                .method("POST")
                .uri("/api/workspace/create")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "path": dir.join("unsafe").to_string_lossy(),
                        "name": name,
                        "language": "Rust",
                    })
                    .to_string(),
                ))
                .expect("valid create request");
            let response = call(app.clone(), request).await;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "name {name:?}");
        }

        assert!(!dir.join("unsafe").exists(), "no directory may be created");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn workspace_blueprint_route_resolves_a_path() {
        let dir =
            std::env::temp_dir().join(format!("fnscope-ws-bp-{}-{}", std::process::id(), stamp()));
        std::fs::create_dir_all(&dir).expect("temp dir must be creatable");

        let app = workspace::workspace_router(store_workspace_config(&dir));
        let target = dir.join("demo");
        let create = Request::builder()
            .method("POST")
            .uri("/api/workspace/create")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({
                    "path": target.to_string_lossy(),
                    "name": "demo",
                    "language": "Go",
                })
                .to_string(),
            ))
            .expect("valid create request");
        let created = body_json(call(app.clone(), create).await).await;
        let scope_id = created["scopeId"].as_str().expect("scopeId").to_owned();

        let response = call(
            app.clone(),
            Request::builder()
                .uri(blueprint_uri(&target))
                .body(Body::empty())
                .expect("valid blueprint request"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_json(response).await;
        assert_eq!(body["ok"], true);
        assert_eq!(body["scopeId"].as_str(), Some(scope_id.as_str()));
        assert_eq!(body["project"]["language"], "Go");

        let missing = call(
            app,
            Request::builder()
                .uri(blueprint_uri(&dir.join("absent")))
                .body(Body::empty())
                .expect("valid request"),
        )
        .await;
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Builds a request with an optional JSON body for the schema routes.
    fn schema_request(method: &str, uri: &str, body: Option<Value>) -> Request<Body> {
        let builder = Request::builder().method(method).uri(uri);
        match body {
            Some(body) => builder
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .expect("valid schema request"),
            None => builder.body(Body::empty()).expect("valid schema request"),
        }
    }

    /// Creates an empty stored project and returns the router plus its scope id.
    async fn schema_project_app(dir: &Path) -> (Router, String) {
        let app = workspace::workspace_router(store_workspace_config(dir));
        let target = dir.join("demo");
        let response = call(
            app.clone(),
            schema_request(
                "POST",
                "/api/workspace/create",
                Some(json!({
                    "path": target.to_string_lossy(),
                    "name": "demo",
                    "language": "Rust",
                })),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_json(response).await;
        let scope_id = body["scopeId"]
            .as_str()
            .expect("create returns a scope id")
            .to_owned();
        (app, scope_id)
    }

    #[tokio::test]
    async fn blueprint_check_route_is_read_only_and_maps_scope_statuses() {
        let dir = std::env::temp_dir().join(format!(
            "fnscope-blueprint-check-{}-{}",
            std::process::id(),
            stamp()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir must be creatable");
        let (app, scope_id) = schema_project_app(&dir).await;

        let created = call(
            app.clone(),
            schema_request(
                "POST",
                &format!("/api/scopes/{scope_id}/schemas"),
                Some(json!({
                    "name": "Wallet",
                    "fields": [
                        {"name": "id", "fieldType": "uuid", "required": true},
                        {"name": "balance", "fieldType": "float", "required": true}
                    ]
                })),
            ),
        )
        .await;
        assert_eq!(created.status(), StatusCode::OK);

        let checked = call(
            app.clone(),
            schema_request(
                "POST",
                &format!("/api/scopes/{scope_id}/blueprint/check"),
                Some(json!({})),
            ),
        )
        .await;
        assert_eq!(checked.status(), StatusCode::OK);
        let body = body_json(checked).await;
        let findings = body["findings"].as_array().expect("findings array");
        assert!(findings
            .iter()
            .any(|finding| finding["rule"] == "money_as_float"));
        assert_eq!(body["checked"]["schemas"], 1);
        assert_eq!(body["checked"]["drafts"], 0);
        assert_eq!(body["checked"]["edges"], 0);
        assert_eq!(body["checked"]["rules"], 9);

        // The check must not touch the stored schema.
        let listed = body_json(
            call(
                app.clone(),
                schema_request("GET", &format!("/api/scopes/{scope_id}/schemas"), None),
            )
            .await,
        )
        .await;
        assert_eq!(listed["schemas"][0]["fields"][1]["fieldType"], "float");

        let missing = call(
            app,
            schema_request("POST", "/api/scopes/absent/blueprint/check", None),
        )
        .await;
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);

        // A database path that is a directory makes the store fail to open; the route
        // must answer 503 instead of panicking or falling back to an empty check.
        let mut config = store_workspace_config(&dir);
        config.db_path = Some(dir.clone());
        config.scopes = vec![workspace::ScopeConfig {
            id: "demo".to_owned(),
            label: "demo".to_owned(),
            note: String::new(),
            scan_root: dir.clone(),
            display_root: ".".to_owned(),
            manifest_path: PathBuf::new(),
            project_root: Some(dir.to_string_lossy().into_owned()),
            default_function_id: None,
            invoke_mode: Some(InvokeMode::Simulate),
        }];
        config.default_scope = "demo".to_owned();
        let unavailable = call(
            workspace::workspace_router(config),
            schema_request("POST", "/api/scopes/demo/blueprint/check", None),
        )
        .await;
        assert_eq!(unavailable.status(), StatusCode::SERVICE_UNAVAILABLE);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Creates an empty TypeScript project so generation paths are the TS defaults.
    async fn generate_project_app(dir: &Path) -> (Router, String) {
        let app = workspace::workspace_router(store_workspace_config(dir));
        let target = dir.join("demo");
        let response = call(
            app.clone(),
            schema_request(
                "POST",
                "/api/workspace/create",
                Some(json!({
                    "path": target.to_string_lossy(),
                    "name": "demo",
                    "language": "TypeScript",
                })),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_json(response).await;
        let scope_id = body["scopeId"]
            .as_str()
            .expect("create returns a scope id")
            .to_owned();
        (app, scope_id)
    }

    #[tokio::test]
    async fn generate_dry_run_is_read_only_and_apply_scans_the_new_function() {
        let dir = std::env::temp_dir().join(format!(
            "fnscope-generate-{}-{}",
            std::process::id(),
            stamp()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir must be creatable");
        let (app, scope_id) = generate_project_app(&dir).await;
        let target = dir.join("demo");

        let schema = call(
            app.clone(),
            schema_request(
                "POST",
                &format!("/api/scopes/{scope_id}/schemas"),
                Some(json!({
                    "name": "User",
                    "fields": [
                        {"name": "id", "fieldType": "uuid", "required": true},
                        {"name": "email", "fieldType": "string", "required": true}
                    ]
                })),
            ),
        )
        .await;
        assert_eq!(schema.status(), StatusCode::OK);
        let draft = call(
            app.clone(),
            schema_request(
                "POST",
                &format!("/api/scopes/{scope_id}/drafts"),
                Some(json!({
                    "kind": "function",
                    "name": "createUser",
                    "module": "accounts",
                    "inputs": [{"name": "email", "fieldType": "string", "required": true}],
                    "steps": [{"title": "Normalize the email"}],
                    "returns": "string"
                })),
            ),
        )
        .await;
        assert_eq!(draft.status(), StatusCode::CREATED);

        let before = body_json(
            call(
                app.clone(),
                schema_request(
                    "GET",
                    &format!("/api/scopes/{scope_id}/fn-graph.json"),
                    None,
                ),
            )
            .await,
        )
        .await;
        assert_eq!(before["functions"].as_array().expect("array").len(), 0);

        let dry = call(
            app.clone(),
            schema_request(
                "POST",
                &format!("/api/scopes/{scope_id}/generate"),
                Some(json!({ "dryRun": true })),
            ),
        )
        .await;
        assert_eq!(dry.status(), StatusCode::OK);
        let plan = body_json(dry).await;
        assert_eq!(plan["applied"], false);
        assert_eq!(plan["created"], 2);
        assert_eq!(plan["blocked"], 0);
        assert!(
            !target.join("src/models.ts").exists(),
            "dry run writes nothing"
        );
        assert!(!target.join("src/accounts/create-user.ts").exists());
        let unchanged_graph = body_json(
            call(
                app.clone(),
                schema_request(
                    "GET",
                    &format!("/api/scopes/{scope_id}/fn-graph.json"),
                    None,
                ),
            )
            .await,
        )
        .await;
        assert_eq!(
            unchanged_graph["functions"]
                .as_array()
                .expect("array")
                .len(),
            0,
            "dry run leaves the graph unchanged"
        );

        let applied = call(
            app.clone(),
            schema_request(
                "POST",
                &format!("/api/scopes/{scope_id}/generate"),
                Some(json!({})),
            ),
        )
        .await;
        assert_eq!(applied.status(), StatusCode::OK);
        let plan = body_json(applied).await;
        assert_eq!(plan["applied"], true);
        assert_eq!(plan["created"], 2);
        assert_eq!(plan["links"].as_array().expect("links").len(), 1);
        assert!(target.join("src/models.ts").exists());
        let draft_body = std::fs::read_to_string(target.join("src/accounts/create-user.ts"))
            .expect("draft file");
        assert!(draft_body.starts_with("// fnscope:generated"));

        let graph = body_json(
            call(
                app.clone(),
                schema_request(
                    "GET",
                    &format!("/api/scopes/{scope_id}/fn-graph.json"),
                    None,
                ),
            )
            .await,
        )
        .await;
        assert!(
            graph["functions"]
                .as_array()
                .expect("functions")
                .iter()
                .any(|function| function["name"] == "createUser"),
            "the generated function must be scanned into the graph: {graph}"
        );

        let second = call(
            app.clone(),
            schema_request(
                "POST",
                &format!("/api/scopes/{scope_id}/generate"),
                Some(json!({})),
            ),
        )
        .await;
        let second = body_json(second).await;
        assert_eq!(second["unchanged"], 2);
        assert_eq!(second["created"], 0);

        // An unowned target is blocked; a later overwrite replaces it.
        std::fs::write(target.join("src/models.ts"), "// hand written models\n")
            .expect("plant schema");
        std::fs::write(
            target.join("src/accounts/create-user.ts"),
            "export function createUser() {}\n",
        )
        .expect("plant draft");
        let blocked = call(
            app.clone(),
            schema_request(
                "POST",
                &format!("/api/scopes/{scope_id}/generate"),
                Some(json!({})),
            ),
        )
        .await;
        assert_eq!(blocked.status(), StatusCode::CONFLICT);
        assert_eq!(
            std::fs::read_to_string(target.join("src/accounts/create-user.ts"))
                .expect("blocked file"),
            "export function createUser() {}\n"
        );

        let overwritten = call(
            app,
            schema_request(
                "POST",
                &format!("/api/scopes/{scope_id}/generate"),
                Some(json!({ "overwrite": true })),
            ),
        )
        .await;
        assert_eq!(overwritten.status(), StatusCode::OK);
        let plan = body_json(overwritten).await;
        assert_eq!(plan["updated"], 2);
        assert!(
            std::fs::read_to_string(target.join("src/accounts/create-user.ts"))
                .expect("updated")
                .starts_with("// fnscope:generated")
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn generate_route_maps_bad_bodies_and_unknown_scopes() {
        let dir = std::env::temp_dir().join(format!(
            "fnscope-generate-errors-{}-{}",
            std::process::id(),
            stamp()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir must be creatable");
        let (app, scope_id) = generate_project_app(&dir).await;

        let malformed = call(
            app.clone(),
            Request::builder()
                .method("POST")
                .uri(format!("/api/scopes/{scope_id}/generate"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("not json"))
                .expect("request"),
        )
        .await;
        assert_eq!(malformed.status(), StatusCode::BAD_REQUEST);

        let missing = call(
            app,
            schema_request("POST", "/api/scopes/absent/generate", Some(json!({}))),
        )
        .await;
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);

        // A database path that is a directory makes the store unavailable.
        let mut config = store_workspace_config(&dir);
        config.db_path = Some(dir.clone());
        config.scopes = vec![workspace::ScopeConfig {
            id: "demo".to_owned(),
            label: "demo".to_owned(),
            note: String::new(),
            scan_root: dir.clone(),
            display_root: ".".to_owned(),
            manifest_path: PathBuf::new(),
            project_root: Some(dir.to_string_lossy().into_owned()),
            default_function_id: None,
            invoke_mode: Some(InvokeMode::Simulate),
        }];
        config.default_scope = "demo".to_owned();
        let unavailable = call(
            workspace::workspace_router(config),
            schema_request("POST", "/api/scopes/demo/generate", Some(json!({}))),
        )
        .await;
        assert_eq!(unavailable.status(), StatusCode::SERVICE_UNAVAILABLE);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn schema_routes_create_list_update_and_delete() {
        let dir =
            std::env::temp_dir().join(format!("fnscope-schema-{}-{}", std::process::id(), stamp()));
        std::fs::create_dir_all(&dir).expect("temp dir must be creatable");
        let (app, scope_id) = schema_project_app(&dir).await;
        let base = format!("/api/scopes/{scope_id}/schemas");

        let created = call(
            app.clone(),
            schema_request(
                "POST",
                &base,
                Some(json!({
                    "name": "User",
                    "description": "A person with an account.",
                    "fields": [
                        {"name": "id", "fieldType": "uuid", "required": true,
                         "constraints": {"unique": true}},
                        {"name": "email", "fieldType": "string", "required": true}
                    ],
                    "relations": []
                })),
            ),
        )
        .await;
        assert_eq!(created.status(), StatusCode::OK);
        let user = body_json(created).await["schema"].clone();
        let user_id = user["id"].as_str().expect("schema id").to_owned();
        let email_id = user["fields"][1]["id"]
            .as_str()
            .expect("field id")
            .to_owned();
        assert!(user_id.starts_with("sch_"));

        let wallet = call(
            app.clone(),
            schema_request(
                "POST",
                &base,
                Some(json!({
                    "name": "Wallet",
                    "fields": [{"name": "balance", "fieldType": "money", "required": true}],
                    "relations": [{"kind": "belongsTo", "targetSchemaId": user_id.clone(), "label": "owner"}]
                })),
            ),
        )
        .await;
        assert_eq!(wallet.status(), StatusCode::OK);
        let wallet = body_json(wallet).await["schema"].clone();
        let wallet_id = wallet["id"].as_str().expect("wallet id").to_owned();

        let listed = body_json(call(app.clone(), schema_request("GET", &base, None)).await).await;
        let schemas = listed["schemas"].as_array().expect("schema array");
        assert_eq!(schemas.len(), 2);
        assert_eq!(schemas[0]["name"], "User");
        assert_eq!(schemas[1]["name"], "Wallet");
        assert_eq!(schemas[1]["relations"][0]["targetSchemaId"], user_id);

        let updated = call(
            app.clone(),
            schema_request(
                "PUT",
                &format!("{base}/{user_id}"),
                Some(json!({
                    "id": user_id.clone(),
                    "name": "User",
                    "fields": [
                        {"id": user["fields"][0]["id"], "name": "id", "fieldType": "uuid", "required": true},
                        {"id": email_id, "name": "email", "fieldType": "string", "required": true},
                        {"name": "createdAt", "fieldType": "datetime", "required": true}
                    ],
                    "relations": []
                })),
            ),
        )
        .await;
        assert_eq!(updated.status(), StatusCode::OK);
        let updated = body_json(updated).await["schema"].clone();
        assert_eq!(updated["id"], user_id.as_str());
        assert_eq!(updated["fields"][0]["id"], user["fields"][0]["id"]);
        assert_eq!(updated["fields"][1]["id"], email_id.as_str());
        assert_eq!(updated["fields"].as_array().unwrap().len(), 3);

        let blocked = call(
            app.clone(),
            schema_request("DELETE", &format!("{base}/{user_id}"), None),
        )
        .await;
        assert_eq!(blocked.status(), StatusCode::CONFLICT);
        let blocked = body_json(blocked).await;
        assert_eq!(blocked["error"], "schema is still referenced");
        assert_eq!(blocked["referrers"][0]["schemaId"], wallet_id.as_str());

        let deleted_wallet = call(
            app.clone(),
            schema_request("DELETE", &format!("{base}/{wallet_id}"), None),
        )
        .await;
        assert_eq!(deleted_wallet.status(), StatusCode::OK);
        assert_eq!(
            body_json(deleted_wallet).await["deleted"],
            wallet_id.as_str()
        );

        let deleted_user = call(
            app.clone(),
            schema_request("DELETE", &format!("{base}/{user_id}"), None),
        )
        .await;
        assert_eq!(deleted_user.status(), StatusCode::OK);

        let empty = body_json(call(app, schema_request("GET", &base, None)).await).await;
        assert_eq!(empty["schemas"].as_array().expect("array").len(), 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn agent_tool_call_route_rejects_bad_access_and_plan_mutations() {
        let dir = std::env::temp_dir().join(format!(
            "fnscope-agent-tool-call-{}-{}",
            std::process::id(),
            stamp()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir must be creatable");
        let (app, scope_id) = schema_project_app(&dir).await;
        let url = format!("/api/scopes/{scope_id}/agent/tools/call");

        let bad_access = call(
            app.clone(),
            schema_request(
                "POST",
                &url,
                Some(json!({ "name": "goal.list", "arguments": {}, "access": "owner" })),
            ),
        )
        .await;
        assert_eq!(bad_access.status(), StatusCode::BAD_REQUEST);
        assert!(body_json(bad_access).await["error"]
            .as_str()
            .expect("error text")
            .contains("unknown access level"));

        let plan_mutation = call(
            app.clone(),
            schema_request(
                "POST",
                &url,
                Some(json!({
                    "name": "workspace.write_file",
                    "arguments": { "path": "README.md", "content": "x" },
                    "mode": "plan"
                })),
            ),
        )
        .await;
        assert_eq!(plan_mutation.status(), StatusCode::FORBIDDEN);
        assert!(body_json(plan_mutation).await["error"]
            .as_str()
            .expect("error text")
            .contains("plan mode is read-only"));
        assert!(!dir.join("demo").join("README.md").exists());

        let plan_read = call(
            app.clone(),
            schema_request(
                "POST",
                &url,
                Some(json!({ "name": "goal.list", "arguments": {}, "mode": "plan" })),
            ),
        )
        .await;
        assert_eq!(plan_read.status(), StatusCode::OK);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn schema_routes_report_status_codes_for_bad_input() {
        let dir = std::env::temp_dir().join(format!(
            "fnscope-schema-status-{}-{}",
            std::process::id(),
            stamp()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir must be creatable");
        let (app, scope_id) = schema_project_app(&dir).await;
        let base = format!("/api/scopes/{scope_id}/schemas");

        let duplicate_body = json!({
            "id": "sch_fixed",
            "name": "User",
            "fields": [{"name": "email", "fieldType": "string"}]
        });
        assert_eq!(
            call(
                app.clone(),
                schema_request("POST", &base, Some(duplicate_body.clone()))
            )
            .await
            .status(),
            StatusCode::OK
        );
        assert_eq!(
            call(
                app.clone(),
                schema_request("POST", &base, Some(duplicate_body))
            )
            .await
            .status(),
            StatusCode::CONFLICT
        );

        let missing_update = call(
            app.clone(),
            schema_request(
                "PUT",
                &format!("{base}/sch_absent"),
                Some(json!({"name": "Ghost", "fields": []})),
            ),
        )
        .await;
        assert_eq!(missing_update.status(), StatusCode::NOT_FOUND);

        let invalid = call(
            app.clone(),
            schema_request(
                "POST",
                &base,
                Some(json!({
                    "name": "Broken",
                    "fields": [
                        {"name": "a", "fieldType": "string"},
                        {"name": " A ", "fieldType": "integer"}
                    ]
                })),
            ),
        )
        .await;
        assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);

        let mismatched = call(
            app.clone(),
            schema_request(
                "PUT",
                &format!("{base}/sch_fixed"),
                Some(json!({"id": "sch_other", "name": "User", "fields": []})),
            ),
        )
        .await;
        assert_eq!(mismatched.status(), StatusCode::BAD_REQUEST);

        let unknown_scope = call(
            app.clone(),
            schema_request("GET", "/api/scopes/not-a-scope/schemas", None),
        )
        .await;
        assert_eq!(unknown_scope.status(), StatusCode::NOT_FOUND);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn draft_routes_wrap_records_and_round_trip_crud() {
        let dir =
            std::env::temp_dir().join(format!("fnscope-draft-{}-{}", std::process::id(), stamp()));
        std::fs::create_dir_all(&dir).expect("temp dir must be creatable");
        let (app, scope_id) = schema_project_app(&dir).await;
        let schemas = format!("/api/scopes/{scope_id}/schemas");
        let drafts = format!("/api/scopes/{scope_id}/drafts");

        let user = body_json(
            call(
                app.clone(),
                schema_request(
                    "POST",
                    &schemas,
                    Some(json!({"name": "Order", "fields": []})),
                ),
            )
            .await,
        )
        .await["schema"]
            .clone();
        let schema_id = user["id"].as_str().expect("schema id").to_owned();

        let created = call(
            app.clone(),
            schema_request(
                "POST",
                &drafts,
                Some(json!({
                    "kind": "controller",
                    "name": "POST /checkout",
                    "inputs": [{"name": "amount", "fieldType": "money", "required": true}],
                    "steps": [{"title": "Charge the card"}],
                    "edges": [{"targetSchemaId": schema_id, "kind": "mutates"}]
                })),
            ),
        )
        .await;
        assert_eq!(created.status(), StatusCode::CREATED);
        let created = body_json(created).await;
        let draft = created["draft"].clone();
        let fn_id = draft["id"].as_str().expect("draft id").to_owned();
        let input_id = draft["inputs"][0]["id"]
            .as_str()
            .expect("input id")
            .to_owned();
        assert!(fn_id.starts_with("dfn_"));
        assert_eq!(draft["edges"][0]["fnId"], fn_id.as_str());
        assert!(
            created.get("ok").is_none(),
            "create body is the draft wrapper"
        );

        let listed = body_json(call(app.clone(), schema_request("GET", &drafts, None)).await).await;
        assert_eq!(listed["drafts"].as_array().expect("array").len(), 1);
        assert!(
            listed.get("ok").is_none(),
            "list body is the drafts wrapper"
        );

        let updated = call(
            app.clone(),
            schema_request(
                "PUT",
                &format!("{drafts}/{fn_id}"),
                Some(json!({
                    "id": fn_id.clone(),
                    "kind": "controller",
                    "name": "POST /checkout v2",
                    "inputs": [
                        {"id": input_id.clone(), "name": "amount", "fieldType": "money"},
                        {"name": "currency", "fieldType": "string"}
                    ],
                    "steps": [],
                    "edges": [{"targetSchemaId": schema_id, "kind": "reads"}]
                })),
            ),
        )
        .await;
        assert_eq!(updated.status(), StatusCode::OK);
        let updated = body_json(updated).await["draft"].clone();
        assert_eq!(updated["id"], fn_id.as_str());
        assert_eq!(updated["inputs"][0]["id"], input_id.as_str());
        assert_eq!(updated["inputs"].as_array().expect("inputs").len(), 2);
        assert!(updated["steps"].as_array().expect("steps").is_empty());

        let deleted = call(
            app.clone(),
            schema_request("DELETE", &format!("{drafts}/{fn_id}"), None),
        )
        .await;
        assert_eq!(deleted.status(), StatusCode::OK);
        assert_eq!(body_json(deleted).await["deleted"], fn_id.as_str());

        let empty = body_json(call(app, schema_request("GET", &drafts, None)).await).await;
        assert_eq!(empty["drafts"].as_array().expect("array").len(), 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn draft_routes_report_status_codes_for_bad_input() {
        let dir = std::env::temp_dir().join(format!(
            "fnscope-draft-status-{}-{}",
            std::process::id(),
            stamp()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir must be creatable");
        let (app, scope_id) = schema_project_app(&dir).await;
        let base = format!("/api/scopes/{scope_id}/drafts");

        let fixed = json!({"id": "dfn_fixed", "kind": "service", "name": "Orders"});
        assert_eq!(
            call(
                app.clone(),
                schema_request("POST", &base, Some(fixed.clone()))
            )
            .await
            .status(),
            StatusCode::CREATED
        );
        assert_eq!(
            call(app.clone(), schema_request("POST", &base, Some(fixed)))
                .await
                .status(),
            StatusCode::CONFLICT
        );

        let missing_update = call(
            app.clone(),
            schema_request(
                "PUT",
                &format!("{base}/dfn_absent"),
                Some(json!({"kind": "service", "name": "Ghost"})),
            ),
        )
        .await;
        assert_eq!(missing_update.status(), StatusCode::NOT_FOUND);

        let invalid = call(
            app.clone(),
            schema_request(
                "POST",
                &base,
                Some(json!({"kind": "service", "name": "   "})),
            ),
        )
        .await;
        assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);

        let mismatched = call(
            app.clone(),
            schema_request(
                "PUT",
                &format!("{base}/dfn_fixed"),
                Some(json!({"id": "dfn_other", "kind": "service", "name": "Orders"})),
            ),
        )
        .await;
        assert_eq!(mismatched.status(), StatusCode::BAD_REQUEST);

        let unknown_scope = call(
            app.clone(),
            schema_request("GET", "/api/scopes/not-a-scope/drafts", None),
        )
        .await;
        assert_eq!(unknown_scope.status(), StatusCode::NOT_FOUND);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn draft_routes_accept_peer_draft_edges_and_reject_unknown_targets() {
        let dir = std::env::temp_dir().join(format!(
            "fnscope-draft-peer-{}-{}",
            std::process::id(),
            stamp()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir must be creatable");
        let (app, scope_id) = schema_project_app(&dir).await;
        let base = format!("/api/scopes/{scope_id}/drafts");

        let validate = call(
            app.clone(),
            schema_request(
                "POST",
                &base,
                Some(
                    json!({"id": "dfn_validate", "kind": "function", "name": "validateGuestInput"}),
                ),
            ),
        )
        .await;
        assert_eq!(validate.status(), StatusCode::CREATED);

        let caller = call(
            app.clone(),
            schema_request(
                "POST",
                &base,
                Some(json!({
                    "id": "dfn_create",
                    "kind": "service",
                    "name": "createReservation",
                    "edges": [{
                        "targetKind": "draft",
                        "targetId": "dfn_validate",
                        "kind": "calls"
                    }]
                })),
            ),
        )
        .await;
        assert_eq!(caller.status(), StatusCode::CREATED);
        let draft = body_json(caller).await["draft"].clone();
        assert_eq!(draft["edges"][0]["targetKind"], "draft");
        assert_eq!(draft["edges"][0]["targetId"], "dfn_validate");
        assert_eq!(draft["edges"][0]["targetDraftId"], "dfn_validate");

        let missing = call(
            app.clone(),
            schema_request(
                "POST",
                &base,
                Some(json!({
                    "id": "dfn_bad",
                    "kind": "service",
                    "name": "badCall",
                    "edges": [{"targetDraftId": "dfn_missing", "kind": "calls"}]
                })),
            ),
        )
        .await;
        assert_eq!(missing.status(), StatusCode::BAD_REQUEST);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn ui_ack_rejects_invalid_image_payloads() {
        let dir = std::env::temp_dir().join(format!(
            "fnscope-ack-image-{}-{}",
            std::process::id(),
            stamp()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir must be creatable");
        let (app, scope_id) = schema_project_app(&dir).await;
        let uri = format!("/api/scopes/{scope_id}/assistant/ui-ack/cmd-test");
        let bad_mime = call(
            app.clone(),
            schema_request(
                "POST",
                &uri,
                Some(json!({
                    "ok": true,
                    "snapshot": {},
                    "image": { "mime": "image/gif", "data": "AAAA" }
                })),
            ),
        )
        .await;
        assert_eq!(bad_mime.status(), StatusCode::BAD_REQUEST);
        let empty = call(
            app,
            schema_request(
                "POST",
                &uri,
                Some(json!({
                    "ok": true,
                    "snapshot": {},
                    "image": { "mime": "image/jpeg", "data": "   " }
                })),
            ),
        )
        .await;
        assert_eq!(empty.status(), StatusCode::BAD_REQUEST);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn schema_delete_reports_draft_referrers() {
        let dir = std::env::temp_dir().join(format!(
            "fnscope-draft-referrer-{}-{}",
            std::process::id(),
            stamp()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir must be creatable");
        let (app, scope_id) = schema_project_app(&dir).await;
        let schemas = format!("/api/scopes/{scope_id}/schemas");
        let drafts = format!("/api/scopes/{scope_id}/drafts");

        let target = body_json(
            call(
                app.clone(),
                schema_request("POST", &schemas, Some(json!({"name": "Order"}))),
            )
            .await,
        )
        .await["schema"]
            .clone();
        let schema_id = target["id"].as_str().expect("schema id").to_owned();

        let draft = body_json(
            call(
                app.clone(),
                schema_request(
                    "POST",
                    &drafts,
                    Some(json!({
                        "kind": "controller",
                        "name": "POST /checkout",
                        "edges": [{"targetSchemaId": schema_id.clone(), "kind": "mutates"}]
                    })),
                ),
            )
            .await,
        )
        .await["draft"]
            .clone();
        let fn_id = draft["id"].as_str().expect("draft id").to_owned();
        let edge_id = draft["edges"][0]["id"]
            .as_str()
            .expect("edge id")
            .to_owned();

        let blocked = call(
            app.clone(),
            schema_request("DELETE", &format!("{schemas}/{schema_id}"), None),
        )
        .await;
        assert_eq!(blocked.status(), StatusCode::CONFLICT);
        let blocked = body_json(blocked).await;
        assert_eq!(blocked["error"], "schema is still referenced");
        assert_eq!(blocked["referrers"].as_array().expect("array").len(), 0);
        let referrers = blocked["draftReferrers"].as_array().expect("array");
        assert_eq!(referrers.len(), 1);
        assert_eq!(referrers[0]["fnId"], fn_id.as_str());
        assert_eq!(referrers[0]["name"], "POST /checkout");
        assert_eq!(referrers[0]["edgeIds"][0], edge_id.as_str());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn schema_links_route_returns_merged_touchpoints() {
        let dir = std::env::temp_dir().join(format!(
            "fnscope-schema-links-{}-{}",
            std::process::id(),
            stamp()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir must be creatable");
        let (app, scope_id) = schema_project_app(&dir).await;
        let target = dir.join("demo");
        let store = fnscope_store::Store::open(dir.join("fnscope.db")).expect("store");
        let schema = fnscope_model::SchemaRecord {
            id: "sch_user".to_owned(),
            name: "User".to_owned(),
            description: None,
            fields: vec![
                fnscope_model::SchemaField {
                    id: "fld_id".to_owned(),
                    name: "id".to_owned(),
                    field_type: "uuid".to_owned(),
                    required: true,
                    constraints: Default::default(),
                },
                fnscope_model::SchemaField {
                    id: "fld_email".to_owned(),
                    name: "email".to_owned(),
                    field_type: "string".to_owned(),
                    required: true,
                    constraints: Default::default(),
                },
            ],
            relations: Vec::new(),
            origin: "scanned".to_owned(),
            source_file: Some("models.ts".to_owned()),
        };
        store
            .upsert_scanned_schemas(
                &target,
                &[schema],
                &[fnscope_model::FunctionSchemaLink {
                    fn_id: "src-api-findUser".to_owned(),
                    schema_id: "sch_user".to_owned(),
                    kind: "reads".to_owned(),
                }],
            )
            .expect("merge");

        let response = call(
            app,
            schema_request("GET", &format!("/api/scopes/{scope_id}/schema-links"), None),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_json(response).await;
        assert_eq!(body["links"][0]["fnId"], "src-api-findUser");
        assert_eq!(body["links"][0]["schemaId"], "sch_user");
        assert_eq!(body["links"][0]["kind"], "reads");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Builds a loopback router for the terminal route tests.
    fn terminal_app() -> Router {
        workspace::workspace_router(workspace::WorkspaceConfig {
            scopes: Vec::new(),
            default_scope: DEFAULT_SCOPE.to_owned(),
            bind: "127.0.0.1:0".parse().expect("valid socket address"),
            invoke_mode: InvokeMode::Simulate,
            watch: false,
            db_path: Some(std::env::temp_dir().join(format!(
                "fnscope-terminal-routes-{}-{}",
                std::process::id(),
                stamp()
            ))),
        })
    }

    /// Builds a request with an optional JSON body for the terminal routes.
    fn terminal_request(method: &str, uri: &str, body: Option<Value>) -> Request<Body> {
        let builder = Request::builder().method(method).uri(uri);
        match body {
            Some(body) => builder
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .expect("valid terminal request"),
            None => builder.body(Body::empty()).expect("valid terminal request"),
        }
    }

    /// Reads one SSE chunk, failing the test on timeout or a dead body.
    async fn next_sse_chunk(events: &mut axum::body::BodyDataStream, wait: Duration) -> String {
        let chunk = tokio::time::timeout(wait, events.next())
            .await
            .expect("SSE event within the timeout")
            .expect("SSE stream item")
            .expect("SSE body chunk");
        String::from_utf8_lossy(&chunk).into_owned()
    }

    #[tokio::test]
    async fn terminal_routes_create_list_input_resize_output_stream_and_delete() {
        let app = terminal_app();
        let created = call(
            app.clone(),
            terminal_request(
                "POST",
                "/api/terminal/sessions",
                Some(json!({ "owner": "user" })),
            ),
        )
        .await;
        assert_eq!(created.status(), StatusCode::OK);
        let view = body_json(created).await;
        let id = view["id"].as_str().expect("session id").to_owned();
        assert!(id.starts_with("term-"), "id: {id}");
        assert_eq!(view["owner"], "user");
        assert_eq!(view["status"], "idle");
        assert!(view["command"].is_null());

        // Wait for the shell prompt before writing, so a slow shell cannot swallow the input.
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        loop {
            let output = body_json(
                call(
                    app.clone(),
                    terminal_request("GET", &format!("/api/terminal/sessions/{id}/output"), None),
                )
                .await,
            )
            .await;
            if !output["text"].as_str().unwrap_or_default().is_empty() {
                break;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "shell produced no prompt"
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
        }

        let list = body_json(
            call(
                app.clone(),
                terminal_request("GET", "/api/terminal/sessions", None),
            )
            .await,
        )
        .await;
        assert!(list["sessions"]
            .as_array()
            .expect("sessions")
            .iter()
            .any(|item| item["id"] == id.as_str()));

        let resized = call(
            app.clone(),
            terminal_request(
                "POST",
                &format!("/api/terminal/sessions/{id}/resize"),
                Some(json!({ "rows": 40, "cols": 100 })),
            ),
        )
        .await;
        assert_eq!(resized.status(), StatusCode::NO_CONTENT);

        let streamed = call(
            app.clone(),
            terminal_request("GET", &format!("/api/terminal/sessions/{id}/stream"), None),
        )
        .await;
        assert_eq!(streamed.status(), StatusCode::OK);
        let mut events = streamed.into_body().into_data_stream();
        let first = next_sse_chunk(&mut events, Duration::from_secs(5)).await;
        assert!(first.contains("event: status"), "first event: {first}");
        assert!(
            first.contains("\"status\":\"idle\""),
            "first event: {first}"
        );

        let written = call(
            app.clone(),
            terminal_request(
                "POST",
                &format!("/api/terminal/sessions/{id}/input"),
                Some(json!({ "input": "echo route-$((1+1))-ok\r" })),
            ),
        )
        .await;
        assert_eq!(written.status(), StatusCode::NO_CONTENT);

        // The typed text keeps `$((1+1))`; only executed output has `route-2-ok`.
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        let mut bytes = Vec::new();
        while !String::from_utf8_lossy(&bytes).contains("route-2-ok") {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            assert!(
                !remaining.is_zero(),
                "no output event carried the command output"
            );
            let chunk = next_sse_chunk(&mut events, remaining).await;
            for line in chunk.lines() {
                if let Some(data) = line.strip_prefix("data: ") {
                    if let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(data) {
                        bytes.extend_from_slice(&decoded);
                    }
                }
            }
        }
        assert!(String::from_utf8_lossy(&bytes).contains("route-2-ok"));

        let output = body_json(
            call(
                app.clone(),
                terminal_request(
                    "GET",
                    &format!("/api/terminal/sessions/{id}/output?lines=25"),
                    None,
                ),
            )
            .await,
        )
        .await;
        assert_eq!(output["sessionId"], id.as_str());
        assert!(
            output["text"]
                .as_str()
                .unwrap_or_default()
                .contains("route-2-ok"),
            "output: {output}"
        );

        let deleted = call(
            app.clone(),
            terminal_request("DELETE", &format!("/api/terminal/sessions/{id}"), None),
        )
        .await;
        assert_eq!(deleted.status(), StatusCode::NO_CONTENT);

        // The broadcast closes after delete, so the SSE body must end on its own.
        let ended = tokio::time::timeout(Duration::from_secs(5), async {
            while let Some(item) = events.next().await {
                if item.is_err() {
                    break;
                }
            }
        })
        .await;
        assert!(ended.is_ok(), "stream did not close after delete");

        let list = body_json(
            call(
                app.clone(),
                terminal_request("GET", "/api/terminal/sessions", None),
            )
            .await,
        )
        .await;
        assert!(!list["sessions"]
            .as_array()
            .expect("sessions")
            .iter()
            .any(|item| item["id"] == id.as_str()));
    }

    #[tokio::test]
    async fn terminal_unknown_ids_are_not_found() {
        let app = terminal_app();
        for (method, uri, body) in [
            (
                "POST",
                "/api/terminal/sessions/term-missing/input",
                Some(json!({ "input": "x" })),
            ),
            (
                "POST",
                "/api/terminal/sessions/term-missing/resize",
                Some(json!({ "rows": 24, "cols": 80 })),
            ),
            ("GET", "/api/terminal/sessions/term-missing/output", None),
            ("GET", "/api/terminal/sessions/term-missing/stream", None),
            ("DELETE", "/api/terminal/sessions/term-missing", None),
        ] {
            let response = call(app.clone(), terminal_request(method, uri, body)).await;
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{method} {uri}");
        }
    }

    #[tokio::test]
    async fn terminal_session_cap_is_enforced() {
        let app = terminal_app();
        let mut ids = Vec::new();
        for index in 0..terminal::MAX_SESSIONS {
            let response = call(
                app.clone(),
                terminal_request(
                    "POST",
                    "/api/terminal/sessions",
                    Some(json!({ "owner": "agent", "command": "true" })),
                ),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK, "create {index}");
            let body = body_json(response).await;
            ids.push(body["id"].as_str().expect("session id").to_owned());
        }

        let extra = call(
            app.clone(),
            terminal_request(
                "POST",
                "/api/terminal/sessions",
                Some(json!({ "owner": "agent", "command": "true" })),
            ),
        )
        .await;
        assert_eq!(extra.status(), StatusCode::BAD_REQUEST);
        let body = body_json(extra).await;
        assert!(
            body["error"]
                .as_str()
                .unwrap_or_default()
                .contains("too many terminal sessions"),
            "body: {body}"
        );

        for id in ids {
            let deleted = call(
                app.clone(),
                terminal_request("DELETE", &format!("/api/terminal/sessions/{id}"), None),
            )
            .await;
            assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
        }
    }

    #[tokio::test]
    async fn terminal_create_rejects_a_cwd_that_is_not_a_directory() {
        let app = terminal_app();
        let dir = std::env::temp_dir().join(format!(
            "fnscope-terminal-cwd-{}-{}",
            std::process::id(),
            stamp()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let file = dir.join("not-a-directory.txt");
        std::fs::write(&file, b"plain file").expect("temp file");
        let missing = dir.join("missing-directory");

        for cwd in [file, missing] {
            let response = call(
                app.clone(),
                terminal_request(
                    "POST",
                    "/api/terminal/sessions",
                    Some(json!({
                        "owner": "agent",
                        "command": "printf cwd",
                        "cwd": cwd.to_string_lossy(),
                    })),
                ),
            )
            .await;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST);
            let body = body_json(response).await;
            assert!(
                body["error"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("not a directory"),
                "body: {body}"
            );
        }

        let accepted = call(
            app.clone(),
            terminal_request(
                "POST",
                "/api/terminal/sessions",
                Some(json!({
                    "owner": "agent",
                    "command": "printf cwd",
                    "cwd": dir.to_string_lossy(),
                })),
            ),
        )
        .await;
        assert_eq!(accepted.status(), StatusCode::OK);
        let id = body_json(accepted).await["id"]
            .as_str()
            .expect("session id")
            .to_owned();
        let deleted = call(
            app.clone(),
            terminal_request("DELETE", &format!("/api/terminal/sessions/{id}"), None),
        )
        .await;
        assert_eq!(deleted.status(), StatusCode::NO_CONTENT);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn terminal_sse_lag_is_an_explicit_gap() {
        assert_eq!(
            terminal_sse_payload(Err(BroadcastStreamRecvError::Lagged(9))),
            Some(("gap", "{\"missed\":9}".to_owned()))
        );
    }

    #[tokio::test]
    async fn terminal_routes_are_forbidden_on_a_non_loopback_listener() {
        let config = workspace::WorkspaceConfig {
            scopes: Vec::new(),
            default_scope: DEFAULT_SCOPE.to_owned(),
            bind: "0.0.0.0:0".parse().expect("valid socket address"),
            invoke_mode: InvokeMode::Simulate,
            watch: false,
            db_path: Some(std::env::temp_dir().join(format!(
                "fnscope-terminal-loopback-{}-{}",
                std::process::id(),
                stamp()
            ))),
        };
        let app = build_router(Arc::new(AppState::new(config)));

        let cases = [
            ("GET", "/api/terminal/sessions", None),
            (
                "POST",
                "/api/terminal/sessions",
                Some(json!({ "owner": "user" })),
            ),
            (
                "POST",
                "/api/terminal/sessions/term-1/input",
                Some(json!({ "input": "x" })),
            ),
            (
                "POST",
                "/api/terminal/sessions/term-1/resize",
                Some(json!({ "rows": 24, "cols": 80 })),
            ),
            ("GET", "/api/terminal/sessions/term-1/output", None),
            ("GET", "/api/terminal/sessions/term-1/stream", None),
            ("DELETE", "/api/terminal/sessions/term-1", None),
        ];
        for (method, uri, body) in cases {
            let request = match body {
                Some(value) => Request::builder()
                    .method(method)
                    .uri(uri)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(value.to_string()))
                    .expect("valid terminal request"),
                None => Request::builder()
                    .method(method)
                    .uri(uri)
                    .body(Body::empty())
                    .expect("valid terminal request"),
            };
            let response = call(app.clone(), request).await;
            assert_eq!(response.status(), StatusCode::FORBIDDEN, "{method} {uri}");
        }
    }

    #[tokio::test]
    async fn cancel_route_reports_and_cancels_live_turns_for_the_scope() {
        let (state, root, dir) = assistant_store_state(None);
        let id = state.registry.default_scope();
        let token = state.runs.begin(&root, "s1");

        let response =
            session::cancel_scoped_assistant(State(Arc::clone(&state)), AxumPath(id.clone())).await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_json(response).await;
        assert_eq!(body["ok"], true);
        assert_eq!(body["cancelled"], 1);
        assert!(token.is_cancelled());

        state.runs.end(&root, "s1", &token);
        let response =
            session::cancel_scoped_assistant(State(Arc::clone(&state)), AxumPath(id)).await;
        let body = body_json(response).await;
        assert_eq!(body["cancelled"], 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn deleting_a_project_cancels_its_live_turn_before_forgetting() {
        let (state, root, dir) = assistant_store_state(None);
        let id = state.registry.default_scope();
        let token = state.runs.begin(&root, "s1");

        // Stand in for the loop observing the token and retiring its own entry,
        // so the delete does not sit out the full bounded wait.
        let runs = Arc::clone(&state.runs);
        let watched = token.clone();
        let watched_root = root.clone();
        let watcher = tokio::spawn(async move {
            while !watched.is_cancelled() {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            runs.end(&watched_root, "s1", &watched);
        });

        let response = remove_scope(State(Arc::clone(&state)), AxumPath(id)).await;
        assert_eq!(response.status(), StatusCode::OK);
        watcher.await.expect("watcher");
        assert!(token.is_cancelled());
        let store = state.registry.store().expect("store");
        assert!(store
            .blueprint(std::path::Path::new(&root))
            .expect("blueprint")
            .is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn ask_archives_user_and_assistant_turns_with_m_refs() {
        let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (app, root, dir) = assistant_store_router(Some(Arc::new(MockAssistant {
            prompts: Arc::clone(&prompts),
        })));

        let response = call(
            app.clone(),
            assistant_request("/api/assistant", "target", "What does it do?", Vec::new()),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let asked = body_json(response).await;
        assert_eq!(asked["ok"], true);
        assert_eq!(asked["userSeq"], 1);
        assert_eq!(asked["assistantSeq"], 2);
        assert_eq!(asked["assistantStatus"], "complete");
        assert!(asked["sessionId"]
            .as_str()
            .is_some_and(|id| id.starts_with("as_")));

        let session = body_json(
            call(
                app.clone(),
                Request::builder()
                    .uri("/api/scopes/default/assistant/session")
                    .body(Body::empty())
                    .expect("valid session request"),
            )
            .await,
        )
        .await;
        assert_eq!(session["session"]["focusSeq"], 0);
        assert!(session["session"]["cultureNotes"]
            .as_str()
            .is_some_and(|notes| notes.contains("turnMap")));
        assert_eq!(session["messages"][0]["ref"], "m1");
        assert_eq!(session["messages"][0]["role"], "user");
        assert_eq!(session["messages"][0]["content"], "What does it do?");
        assert_eq!(session["messages"][0]["status"], "complete");
        assert_eq!(session["messages"][1]["ref"], "m2");
        assert_eq!(session["messages"][1]["role"], "assistant");
        assert_eq!(
            session["messages"][1]["content"],
            "The selected function reads its input and returns a value."
        );
        assert_eq!(session["messages"][1]["status"], "complete");

        let global = body_json(
            call(
                app,
                Request::builder()
                    .uri(format!(
                        "/api/assistant/session?scopeId={}",
                        encode_query(&root)
                    ))
                    .body(Body::empty())
                    .expect("valid global session request"),
            )
            .await,
        )
        .await;
        assert_eq!(global["messages"].as_array().map(Vec::len), Some(2));
        assert_eq!(global["session"]["scopeId"], root);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn session_reset_advances_focus_and_keeps_the_archive() {
        let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (app, root, dir) = assistant_store_router(Some(Arc::new(MockAssistant { prompts })));
        let _ = call(
            app.clone(),
            assistant_request("/api/assistant", "target", "First?", Vec::new()),
        )
        .await;
        let _ = call(
            app.clone(),
            assistant_request("/api/assistant", "target", "Second?", Vec::new()),
        )
        .await;

        let reset = body_json(
            call(
                app.clone(),
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/assistant/session/reset?scopeId={}",
                        encode_query(&root)
                    ))
                    .body(Body::empty())
                    .expect("valid reset request"),
            )
            .await,
        )
        .await;
        assert_eq!(reset["session"]["focusSeq"], 4);
        assert_eq!(reset["session"]["cultureNotes"], "");
        assert_eq!(reset["messages"].as_array().map(Vec::len), Some(4));

        let missing = call(
            app.clone(),
            Request::builder()
                .uri("/api/assistant/session")
                .body(Body::empty())
                .expect("valid request"),
        )
        .await;
        assert_eq!(missing.status(), StatusCode::BAD_REQUEST);
        let unknown = call(
            app,
            Request::builder()
                .uri("/api/assistant/session?scopeId=not-a-scope")
                .body(Body::empty())
                .expect("valid request"),
        )
        .await;
        assert_eq!(unknown.status(), StatusCode::NOT_FOUND);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn browser_history_is_seeded_once_on_the_first_archived_ask() {
        let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (app, _root, dir) = assistant_store_router(Some(Arc::new(MockAssistant { prompts })));
        let with_history = |question: &str| {
            Request::builder()
                .method("POST")
                .uri("/api/assistant")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "fnId": "target",
                        "question": question,
                        "history": [
                            { "role": "user", "content": "earlier question" },
                            { "role": "assistant", "content": "earlier answer" }
                        ],
                    })
                    .to_string(),
                ))
                .expect("valid assistant request")
        };

        let _ = call(app.clone(), with_history("first new?")).await;
        let first = body_json(
            call(
                app.clone(),
                Request::builder()
                    .uri("/api/scopes/default/assistant/session")
                    .body(Body::empty())
                    .expect("valid request"),
            )
            .await,
        )
        .await;
        let messages = first["messages"].as_array().expect("messages");
        assert_eq!(messages.len(), 4);
        assert_eq!(messages[0]["content"], "earlier question");
        assert_eq!(messages[1]["content"], "earlier answer");
        assert_eq!(messages[2]["ref"], "m3");
        assert_eq!(messages[2]["content"], "first new?");

        let _ = call(app.clone(), with_history("second new?")).await;
        let second = body_json(
            call(
                app,
                Request::builder()
                    .uri("/api/scopes/default/assistant/session")
                    .body(Body::empty())
                    .expect("valid request"),
            )
            .await,
        )
        .await;
        let messages = second["messages"].as_array().expect("messages");
        assert_eq!(messages.len(), 6, "history must not be seeded twice");
        assert_eq!(
            messages
                .iter()
                .filter(|message| message["content"] == "earlier answer")
                .count(),
            1
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_reply_reference_is_persisted_and_quoted_to_the_model() {
        let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (app, _root, dir) = assistant_store_router(Some(Arc::new(MockAssistant {
            prompts: Arc::clone(&prompts),
        })));
        let post = |body: serde_json::Value| {
            Request::builder()
                .method("POST")
                .uri("/api/assistant")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .expect("valid assistant request")
        };
        let _ = call(
            app.clone(),
            post(json!({ "fnId": "target", "question": "original question" })),
        )
        .await;
        let response = body_json(
            call(
                app.clone(),
                post(json!({
                    "fnId": "target",
                    "question": "make it stricter",
                    "replyToSeq": 1,
                    "replySnippet": "original question"
                })),
            )
            .await,
        )
        .await;
        assert_eq!(response["ok"], true);
        let session = body_json(
            call(
                app,
                Request::builder()
                    .uri("/api/scopes/default/assistant/session")
                    .body(Body::empty())
                    .expect("valid request"),
            )
            .await,
        )
        .await;
        let messages = session["messages"].as_array().expect("messages");
        let reply = messages
            .iter()
            .find(|message| message["content"] == "make it stricter")
            .expect("reply turn");
        assert_eq!(reply["replyToSeq"], 1);
        assert_eq!(reply["replySnippet"], "original question");
        let captured = prompts.lock().expect("prompts");
        let prompt = captured.last().expect("prompt");
        assert!(prompt.contains("replying to #m1"));
        assert!(prompt.contains("original question"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn scope_events_project_historical_actions_and_prefer_live_rows() {
        let (app, root, dir) = assistant_store_router(None);
        let store = fnscope_store::Store::open(dir.join("fnscope.db")).expect("open store");
        let session = store
            .get_or_create_assistant_session(&root)
            .expect("session");
        let user = store
            .append_assistant_message(&session.id, "user", "Create it", "complete", None, None)
            .expect("user");
        let actions = r#"[{"verb":"ui","action":"switchView","args":{"view":"map"},"reason":"Show the map"},{"verb":"terminal","action":"run","args":{"command":"echo hi"}}]"#;
        let assistant = store
            .append_assistant_message(
                &session.id,
                "assistant",
                "Done",
                "complete",
                Some(actions),
                Some(&user.id),
            )
            .expect("assistant");
        drop(store);

        let projected = body_json(
            call(
                app.clone(),
                Request::builder()
                    .uri(format!(
                        "/api/scopes/default/assistant/scopes/s{}/events",
                        assistant.seq
                    ))
                    .body(Body::empty())
                    .expect("valid request"),
            )
            .await,
        )
        .await;
        assert_eq!(projected["projected"], true);
        assert_eq!(projected["events"][0]["kind"], "ScopeOpened");
        assert_eq!(projected["events"][1]["kind"], "ActionProposed");
        assert_eq!(projected["events"][1]["payload"]["tool"], "ui.switchView");
        assert_eq!(
            projected["events"].as_array().map(Vec::len),
            Some(6),
            "{projected}"
        );

        let store = fnscope_store::Store::open(dir.join("fnscope.db")).expect("reopen store");
        let scope_id = format!("s{}", assistant.seq);
        store
            .open_agent_scope(
                &scope_id,
                &session.id,
                assistant.seq,
                None,
                "build",
                "Execution Scope",
            )
            .expect("open scope");
        store
            .append_agent_event(
                &session.id,
                &scope_id,
                "ScopeOpened",
                None,
                r#"{"title":"Execution Scope"}"#,
            )
            .expect("event");
        drop(store);

        let live = body_json(
            call(
                app,
                Request::builder()
                    .uri(format!(
                        "/api/scopes/default/assistant/scopes/{scope_id}/events"
                    ))
                    .body(Body::empty())
                    .expect("valid request"),
            )
            .await,
        )
        .await;
        assert_eq!(live["projected"], false);
        assert_eq!(live["scope"]["id"], scope_id);
        assert_eq!(live["scope"]["status"], "open");
        assert_eq!(live["events"].as_array().map(Vec::len), Some(1));
        assert_eq!(live["events"][0]["kind"], "ScopeOpened");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn assistant_stream_drops_another_projects_events_that_reuse_the_same_scope_id() {
        let _lock = agent::stream::test_sse_lock();
        let (state, root, dir) = assistant_store_state(None);
        let app = build_router(Arc::clone(&state));
        let store = state.registry.store().expect("store");
        let own = store
            .get_or_create_assistant_session(&root)
            .expect("own session");
        let foreign = store
            .get_or_create_assistant_session("/projects/some-other-project")
            .expect("foreign session");
        let response = call(
            app,
            Request::builder()
                .uri("/api/scopes/default/assistant/stream")
                .body(Body::empty())
                .expect("valid request"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let mut events = response.into_body().into_data_stream();
        let foreign_event = fnscope_store::AgentEvent {
            id: "ae_foreign".to_owned(),
            scope_id: "s2".to_owned(),
            seq: 1,
            kind: "Observation".to_owned(),
            call_id: None,
            payload_json: r#"{"from":"foreign"}"#.to_owned(),
            created_at: "now".to_owned(),
        };
        let own_event = fnscope_store::AgentEvent {
            id: "ae_own".to_owned(),
            scope_id: "s2".to_owned(),
            seq: 1,
            kind: "ScopeOpened".to_owned(),
            call_id: None,
            payload_json: r#"{"from":"own"}"#.to_owned(),
            created_at: "now".to_owned(),
        };
        agent::stream::publish(&foreign.id, &foreign_event);
        agent::stream::publish(&own.id, &own_event);
        let chunk = next_sse_chunk(&mut events, Duration::from_secs(5)).await;
        assert!(chunk.contains(&own.id), "own frame missing: {chunk}");
        assert!(chunk.contains("ScopeOpened"), "own frame missing: {chunk}");
        assert!(
            chunk.contains("\"sessionId\""),
            "session id missing: {chunk}"
        );
        assert!(
            !chunk.contains(&foreign.id) && !chunk.contains("Observation"),
            "foreign project frame leaked into this stream: {chunk}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Picks one native `workspace.list_dir` call before a final answer.
    struct ListDirAssistant {
        calls: std::sync::atomic::AtomicUsize,
    }

    impl assistant::AssistantBackend for ListDirAssistant {
        fn answer(
            &self,
            _system: &str,
            _history: &[assistant::AssistantMessage],
            _prompt: &str,
            _image: Option<&str>,
        ) -> Result<String, String> {
            Err("native path should be used".to_owned())
        }

        fn answer_with_tools(
            &self,
            _system: &str,
            _history: &[assistant::AssistantMessage],
            _prompt: &str,
            _image: Option<&str>,
            _tools: &[Value],
        ) -> Result<assistant::BackendReply, String> {
            let phase = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if phase == 0 {
                return Ok(assistant::BackendReply::ToolCalls {
                    reasoning: None,
                    text: "Checking the folder.".to_owned(),
                    calls: vec![assistant::NativeToolCall {
                        id: "call-list".to_owned(),
                        name: "workspace.list_dir".to_owned(),
                        arguments: json!({ "path": "." }),
                    }],
                });
            }
            Ok(assistant::BackendReply::Text {
                reasoning: None,
                text: "The folder is empty.".to_owned(),
            })
        }
    }

    #[tokio::test]
    async fn agent_loop_route_runs_read_only_tools_and_streams_persisted_events() {
        let assistant = ListDirAssistant {
            calls: std::sync::atomic::AtomicUsize::new(0),
        };
        let (app, _root, dir) = assistant_store_router(Some(Arc::new(assistant)));
        let response = body_json(
            call(
                app.clone(),
                Request::builder()
                    .method("POST")
                    .uri("/api/assistant")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "fnId": "target",
                            "question": "What is in this folder?",
                            "agentLoop": true,
                        })
                        .to_string(),
                    ))
                    .expect("valid request"),
            )
            .await,
        )
        .await;
        assert_eq!(response["ok"], true);
        assert_eq!(response["answer"], "The folder is empty.");
        assert_eq!(response["assistantStatus"], "complete");
        let scope_id = format!("s{}", response["assistantSeq"].as_i64().expect("seq"));
        let events = body_json(
            call(
                app,
                Request::builder()
                    .uri(format!(
                        "/api/scopes/default/assistant/scopes/{scope_id}/events"
                    ))
                    .body(Body::empty())
                    .expect("valid request"),
            )
            .await,
        )
        .await;
        assert_eq!(events["projected"], false);
        assert_eq!(events["scope"]["status"], "sealed");
        let kinds: Vec<&str> = events["events"]
            .as_array()
            .expect("events")
            .iter()
            .filter_map(|event| event["kind"].as_str())
            .collect();
        assert!(kinds.contains(&"Observation"));
        assert_eq!(kinds.last(), Some(&"ScopeSealed"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn hidden_context_reaches_the_prompt_but_never_the_archive() {
        let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (app, _root, dir) = assistant_store_router(Some(Arc::new(MockAssistant {
            prompts: Arc::clone(&prompts),
        })));
        let _ = call(
            app.clone(),
            Request::builder()
                .method("POST")
                .uri("/api/assistant")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "fnId": "target",
                        "question": "Let's start a new project",
                        "focus": "The user explicitly mentioned: target (src/target.ts:1).",
                        "activeContext": "Active context: {\"activeScope\":\"project-abc\"}",
                    })
                    .to_string(),
                ))
                .expect("valid assistant request"),
        )
        .await;

        let order = {
            let seen = prompts.lock().expect("prompt log");
            let prompt = seen.last().expect("one prompt").clone();
            let focus_at = prompt.find("explicitly mentioned").expect("focus block");
            let context_at = prompt.find("Active context").expect("context block");
            let question_at = prompt.find("Let's start a new project").expect("question");
            (focus_at, context_at, question_at)
        };
        assert!(
            order.0 < order.1 && order.1 < order.2,
            "prompt order must be focus, context, question"
        );

        let session = body_json(
            call(
                app,
                Request::builder()
                    .uri("/api/scopes/default/assistant/session")
                    .body(Body::empty())
                    .expect("valid request"),
            )
            .await,
        )
        .await;
        let messages = session["messages"].as_array().expect("messages");
        let user = messages
            .iter()
            .find(|message| message["role"] == "user")
            .expect("archived user turn");
        assert_eq!(user["content"], "Let's start a new project");
        assert!(
            !messages.iter().any(|message| message["content"]
                .as_str()
                .is_some_and(|content| content.contains("Active context"))),
            "hidden context must never be archived"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn backend_failure_marks_the_placeholder_interrupted() {
        let (app, _root, dir) = assistant_store_router(Some(Arc::new(FailingMockAssistant)));
        let response = call(
            app.clone(),
            assistant_request("/api/assistant", "target", "Will it fail?", Vec::new()),
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
        let failed = body_json(response).await;
        assert_eq!(failed["ok"], false);
        assert_eq!(failed["userSeq"], 1);
        assert_eq!(failed["assistantSeq"], 2);
        assert_eq!(failed["assistantStatus"], "interrupted");

        let session = body_json(
            call(
                app,
                Request::builder()
                    .uri("/api/scopes/default/assistant/session")
                    .body(Body::empty())
                    .expect("valid request"),
            )
            .await,
        )
        .await;
        assert_eq!(session["messages"][0]["status"], "complete");
        assert_eq!(session["messages"][1]["status"], "interrupted");
        assert_eq!(session["messages"][1]["content"], "");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn second_ask_history_comes_from_the_archive_not_request_history() {
        let histories = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (app, _root, dir) =
            assistant_store_router(Some(std::sync::Arc::new(HistoryMockAssistant {
                histories: std::sync::Arc::clone(&histories),
                calls,
            })));

        let first = call(
            app.clone(),
            assistant_request(
                "/api/assistant",
                "target",
                "First archived question",
                Vec::new(),
            ),
        )
        .await;
        assert_eq!(first.status(), StatusCode::OK);

        let second = call(
            app,
            Request::builder()
                .method("POST")
                .uri("/api/assistant")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "fnId": "target",
                        "question": "Second archived question",
                        "history": [
                            { "role": "user", "content": "browser-only sentinel question" },
                            { "role": "assistant", "content": "browser-only sentinel answer" }
                        ],
                    })
                    .to_string(),
                ))
                .expect("valid assistant request"),
        )
        .await;
        assert_eq!(second.status(), StatusCode::OK);

        let recorded = histories.lock().expect("history log");
        assert_eq!(recorded.len(), 2);
        assert!(
            recorded[0].is_empty(),
            "first ask has no archived prior turns"
        );
        let history = &recorded[1];
        assert!(history
            .iter()
            .any(|message| message.content == "First archived question"));
        assert!(history
            .iter()
            .any(|message| message.content == "archive answer 0"));
        assert!(
            !history
                .iter()
                .any(|message| message.content.contains("browser-only")),
            "request.history must not reach the model once the archive exists"
        );
        assert!(
            !history
                .iter()
                .any(|message| message.content.contains("Second archived question")),
            "the current question belongs to the tail, not the hot window"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn global_ai_settings_save_does_not_mutate_existing_sessions() {
        let prompts = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let (app, _root, dir) =
            assistant_store_router(Some(std::sync::Arc::new(MockAssistant { prompts })));

        // Reading the session creates it with the current effective defaults.
        let before = body_json(
            call(
                app.clone(),
                Request::builder()
                    .uri("/api/scopes/default/assistant/session")
                    .body(Body::empty())
                    .expect("valid session request"),
            )
            .await,
        )
        .await;
        assert_eq!(before["session"]["tokenCeiling"], 200_000);
        assert_eq!(before["session"]["compactionMode"], "deterministic");

        let saved = call(
            app.clone(),
            ai_request(
                "PUT",
                "/api/ai/settings",
                json!({
                    "baseUrl": "http://127.0.0.1:9/v1",
                    "model": "mock",
                    "tokenCeiling": 200000,
                    "compactionMode": "llm",
                }),
            ),
        )
        .await;
        assert_eq!(saved.status(), StatusCode::OK);
        let view = body_json(saved).await;
        assert_eq!(view["tokenCeiling"], 200_000);
        assert_eq!(view["compactionMode"], "llm");

        let after = body_json(
            call(
                app,
                Request::builder()
                    .uri("/api/scopes/default/assistant/session")
                    .body(Body::empty())
                    .expect("valid session request"),
            )
            .await,
        )
        .await;
        assert_eq!(after["session"]["tokenCeiling"], 200_000);
        assert_eq!(after["session"]["compactionMode"], "deterministic");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_new_session_inherits_the_effective_ai_settings() {
        let prompts = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let (app, _root, dir) =
            assistant_store_router(Some(std::sync::Arc::new(MockAssistant { prompts })));

        let saved = call(
            app.clone(),
            ai_request(
                "PUT",
                "/api/ai/settings",
                json!({
                    "baseUrl": "http://127.0.0.1:9/v1",
                    "model": "mock",
                    "tokenCeiling": 200000,
                    "compactionMode": "llm",
                }),
            ),
        )
        .await;
        assert_eq!(saved.status(), StatusCode::OK);

        let session = body_json(
            call(
                app,
                Request::builder()
                    .uri("/api/scopes/default/assistant/session")
                    .body(Body::empty())
                    .expect("valid session request"),
            )
            .await,
        )
        .await;
        assert_eq!(session["session"]["tokenCeiling"], 200_000);
        assert_eq!(session["session"]["compactionMode"], "llm");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn scoped_session_settings_update_only_that_scope_and_validate() {
        let prompts = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let (app, root, dir) =
            assistant_store_router(Some(std::sync::Arc::new(MockAssistant { prompts })));

        // Seed a second project directly so the route has something it must not touch.
        let other_store = fnscope_store::Store::open(dir.join("fnscope.db")).expect("open store");
        other_store
            .get_or_create_assistant_session_with_defaults(
                "/projects/other",
                16_000,
                "deterministic",
            )
            .expect("other session");
        drop(other_store);

        let updated = call(
            app.clone(),
            ai_request(
                "POST",
                "/api/scopes/default/assistant/session/settings",
                json!({ "tokenCeiling": 200000, "compactionMode": "llm" }),
            ),
        )
        .await;
        assert_eq!(updated.status(), StatusCode::OK);
        let body = body_json(updated).await;
        assert_eq!(body["session"]["tokenCeiling"], 200_000);
        assert_eq!(body["session"]["compactionMode"], "llm");
        assert!(body["messages"].is_array());

        let current = body_json(
            call(
                app.clone(),
                Request::builder()
                    .uri("/api/scopes/default/assistant/session")
                    .body(Body::empty())
                    .expect("valid session request"),
            )
            .await,
        )
        .await;
        assert_eq!(current["session"]["tokenCeiling"], 200_000);

        let other_store = fnscope_store::Store::open(dir.join("fnscope.db")).expect("open store");
        let other = other_store
            .get_or_create_assistant_session_with_defaults("/projects/other", 200_000, "llm")
            .expect("other session");
        assert_eq!(other.token_ceiling, 16_000);
        assert_eq!(other.compaction_mode, "deterministic");
        drop(other_store);

        let bad_ceiling = call(
            app.clone(),
            ai_request(
                "POST",
                "/api/scopes/default/assistant/session/settings",
                json!({ "tokenCeiling": 12000, "compactionMode": "llm" }),
            ),
        )
        .await;
        assert_eq!(bad_ceiling.status(), StatusCode::BAD_REQUEST);
        let bad_mode = call(
            app.clone(),
            ai_request(
                "POST",
                "/api/scopes/default/assistant/session/settings",
                json!({ "tokenCeiling": 50000, "compactionMode": "magic" }),
            ),
        )
        .await;
        assert_eq!(bad_mode.status(), StatusCode::BAD_REQUEST);
        let blank = call(
            app.clone(),
            ai_request(
                "POST",
                "/api/assistant/session/settings",
                json!({ "tokenCeiling": 50000, "compactionMode": "deterministic" }),
            ),
        )
        .await;
        assert_eq!(blank.status(), StatusCode::BAD_REQUEST);

        let global = call(
            app,
            ai_request(
                "POST",
                &format!(
                    "/api/assistant/session/settings?scopeId={}",
                    encode_query(&root)
                ),
                json!({ "tokenCeiling": 16000, "compactionMode": "deterministic" }),
            ),
        )
        .await;
        assert_eq!(global.status(), StatusCode::OK);
        let body = body_json(global).await;
        assert_eq!(body["session"]["tokenCeiling"], 16_000);
        assert_eq!(body["session"]["compactionMode"], "deterministic");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn plain_assistant_turns_archive_complete_without_actions_json() {
        let (app, _root, dir) = assistant_store_router(Some(Arc::new(MockAssistant {
            prompts: Arc::new(std::sync::Mutex::new(Vec::new())),
        })));
        let response = call(
            app.clone(),
            assistant_request("/api/assistant", "target", "Explain it", Vec::new()),
        )
        .await;
        let answered = body_json(response).await;
        assert_eq!(answered["assistantStatus"], "complete");
        assert!(answered.get("actions").is_none());

        let session = body_json(
            call(
                app,
                Request::builder()
                    .uri("/api/scopes/default/assistant/session")
                    .body(Body::empty())
                    .expect("valid request"),
            )
            .await,
        )
        .await;
        assert_eq!(session["messages"][1]["status"], "complete");
        assert!(session["messages"][1].get("actions").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn goal_skill_plan_routes_round_trip_and_map_errors() {
        let dir = std::env::temp_dir().join(format!(
            "fnscope-goal-routes-{}-{}",
            std::process::id(),
            stamp()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let (app, scope_id) = schema_project_app(&dir).await;
        let base = format!("/api/scopes/{scope_id}");

        let empty = call(
            app.clone(),
            schema_request("GET", &format!("{base}/goals"), None),
        )
        .await;
        assert_eq!(empty.status(), StatusCode::OK);
        let empty = body_json(empty).await;
        assert_eq!(empty["goals"].as_array().unwrap().len(), 0);
        assert!(empty["state"]["activeGoalId"].is_null());
        assert_eq!(empty["state"]["activeSkillId"], "builtin-default");

        let created = call(
            app.clone(),
            schema_request(
                "POST",
                &format!("{base}/goals"),
                Some(json!({
                    "title": "Book rooms",
                    "intent": "Let guests reserve rooms",
                    "constraints": ["No overbooking"]
                })),
            ),
        )
        .await;
        assert_eq!(created.status(), StatusCode::OK);
        let created = body_json(created).await;
        let goal_id = created["goal"]["id"].as_str().expect("goal id").to_owned();
        assert_eq!(created["goal"]["revision"], 1);
        assert_eq!(created["state"]["activeGoalId"], goal_id);

        let listed = call(
            app.clone(),
            schema_request("GET", &format!("{base}/goals"), None),
        )
        .await;
        let listed = body_json(listed).await;
        assert_eq!(listed["goals"].as_array().unwrap().len(), 1);

        let edited = call(
            app.clone(),
            schema_request(
                "PUT",
                &format!("{base}/goals/{goal_id}"),
                Some(json!({ "intent": "Guests reserve rooms and see confirmation" })),
            ),
        )
        .await;
        assert_eq!(edited.status(), StatusCode::OK);
        let edited = body_json(edited).await;
        assert_eq!(edited["revision"], 2);
        assert_eq!(
            edited["intent"],
            "Guests reserve rooms and see confirmation"
        );

        // The agent tool writes proposals through the store; the user approves or rejects by route.
        let store = fnscope_store::Store::open(dir.join("fnscope.db")).expect("shared store");
        let project_root = dir.join("demo");
        let proposal = store
            .propose_goal_edit(
                &project_root,
                &goal_id,
                None,
                Some("Guests reserve rooms, see availability and pay"),
                None,
                "agent proposal",
            )
            .expect("propose")
            .expect("revision");
        assert_eq!(proposal.revision, 3);
        let approved = call(
            app.clone(),
            schema_request(
                "POST",
                &format!("{base}/goals/{goal_id}/revisions/3/approve"),
                None,
            ),
        )
        .await;
        assert_eq!(approved.status(), StatusCode::OK);
        let approved = body_json(approved).await;
        assert_eq!(approved["revision"], 3);
        assert_eq!(
            approved["intent"],
            "Guests reserve rooms, see availability and pay"
        );
        assert_eq!(
            body_json(
                call(
                    app.clone(),
                    schema_request(
                        "POST",
                        &format!("{base}/goals/{goal_id}/revisions/3/approve"),
                        None,
                    ),
                )
                .await
            )
            .await["error"],
            "proposed goal revision not found"
        );

        let proposal = store
            .propose_goal_edit(
                &project_root,
                &goal_id,
                None,
                Some("A rejected rewrite"),
                None,
                "try again",
            )
            .expect("propose")
            .expect("revision");
        let rejected = call(
            app.clone(),
            schema_request(
                "POST",
                &format!(
                    "{base}/goals/{goal_id}/revisions/{}/reject",
                    proposal.revision
                ),
                None,
            ),
        )
        .await;
        assert_eq!(rejected.status(), StatusCode::OK);
        assert_eq!(body_json(rejected).await["status"], "rejected");
        let detail = call(
            app.clone(),
            schema_request("GET", &format!("{base}/goals/{goal_id}"), None),
        )
        .await;
        let detail = body_json(detail).await;
        assert_eq!(
            detail["goal"]["intent"],
            "Guests reserve rooms, see availability and pay"
        );
        assert_eq!(detail["revisions"].as_array().unwrap().len(), 4);

        let skills = call(
            app.clone(),
            schema_request("GET", &format!("{base}/skills"), None),
        )
        .await;
        let skills = body_json(skills).await;
        assert_eq!(skills["skills"][0]["id"], "builtin-default");
        assert_eq!(skills["skills"][0]["builtin"], true);

        let created_skill = call(
            app.clone(),
            schema_request(
                "POST",
                &format!("{base}/skills"),
                Some(json!({
                    "name": "Domain first",
                    "description": "entities before flows",
                    "instructions": "Start with schemas, then drafts, then code"
                })),
            ),
        )
        .await;
        assert_eq!(created_skill.status(), StatusCode::OK);
        let created_skill = body_json(created_skill).await;
        let skill_id = created_skill["id"].as_str().expect("skill id").to_owned();

        let selected = call(
            app.clone(),
            schema_request(
                "PUT",
                &format!("{base}/goal-state"),
                Some(json!({ "activeSkillId": skill_id })),
            ),
        )
        .await;
        assert_eq!(selected.status(), StatusCode::OK);
        assert_eq!(body_json(selected).await["activeSkillId"], skill_id);

        let updated_skill = call(
            app.clone(),
            schema_request(
                "PUT",
                &format!("{base}/skills/{skill_id}"),
                Some(json!({
                    "name": "Domain first v2",
                    "description": "entities before flows",
                    "instructions": "Entities, then patches"
                })),
            ),
        )
        .await;
        assert_eq!(updated_skill.status(), StatusCode::OK);
        assert_eq!(body_json(updated_skill).await["name"], "Domain first v2");

        let builtin_edit = call(
            app.clone(),
            schema_request(
                "PUT",
                &format!("{base}/skills/builtin-default"),
                Some(json!({ "name": "X", "instructions": "Y" })),
            ),
        )
        .await;
        assert_eq!(builtin_edit.status(), StatusCode::BAD_REQUEST);
        let builtin_delete = call(
            app.clone(),
            schema_request("DELETE", &format!("{base}/skills/builtin-default"), None),
        )
        .await;
        assert_eq!(builtin_delete.status(), StatusCode::BAD_REQUEST);

        let saved_plan = call(
            app.clone(),
            schema_request(
                "POST",
                &format!("{base}/plans"),
                Some(json!({
                    "title": "Reservations plan",
                    "summary": "Schema then draft then code",
                    "patches": [
                        { "id": "patch_schema", "title": "Add reservation schema", "summary": "dates and guest" },
                        { "id": "patch_flow", "title": "Draft create reservation", "dependsOn": ["patch_schema"] }
                    ]
                })),
            ),
        )
        .await;
        assert_eq!(saved_plan.status(), StatusCode::OK);
        let saved_plan = body_json(saved_plan).await;
        let plan_id = saved_plan["id"].as_str().expect("plan id").to_owned();
        assert_eq!(saved_plan["goalId"], goal_id);
        assert_eq!(saved_plan["goalRevision"], 3);
        assert_eq!(saved_plan["skillId"], skill_id);
        assert_eq!(saved_plan["patches"].as_array().unwrap().len(), 2);
        assert_eq!(saved_plan["patches"][1]["dependsOn"][0], "patch_schema");

        let bad_plan = call(
            app.clone(),
            schema_request(
                "POST",
                &format!("{base}/plans"),
                Some(json!({
                    "title": "Broken",
                    "patches": [{ "title": "Ghost schema", "schemaIds": ["schema_missing"] }]
                })),
            ),
        )
        .await;
        assert_eq!(bad_plan.status(), StatusCode::BAD_REQUEST);

        let plans = call(
            app.clone(),
            schema_request("GET", &format!("{base}/plans?goalId={goal_id}"), None),
        )
        .await;
        assert_eq!(plans.status(), StatusCode::OK);
        assert_eq!(body_json(plans).await["plans"].as_array().unwrap().len(), 1);
        let one_plan = call(
            app.clone(),
            schema_request("GET", &format!("{base}/plans/{plan_id}"), None),
        )
        .await;
        assert_eq!(one_plan.status(), StatusCode::OK);
        assert_eq!(body_json(one_plan).await["title"], "Reservations plan");

        let deleted_plan = call(
            app.clone(),
            schema_request("DELETE", &format!("{base}/plans/{plan_id}"), None),
        )
        .await;
        assert_eq!(deleted_plan.status(), StatusCode::OK);
        let missing_plan = call(
            app.clone(),
            schema_request("GET", &format!("{base}/plans/{plan_id}"), None),
        )
        .await;
        assert_eq!(missing_plan.status(), StatusCode::NOT_FOUND);

        let deleted_skill = call(
            app.clone(),
            schema_request("DELETE", &format!("{base}/skills/{skill_id}"), None),
        )
        .await;
        assert_eq!(deleted_skill.status(), StatusCode::OK);
        let state = call(
            app.clone(),
            schema_request("GET", &format!("{base}/goal-state"), None),
        )
        .await;
        assert_eq!(body_json(state).await["activeSkillId"], "builtin-default");

        let bad_goal = call(
            app.clone(),
            schema_request("POST", &format!("{base}/goals"), Some(json!({}))),
        )
        .await;
        assert_eq!(bad_goal.status(), StatusCode::BAD_REQUEST);
        let deleted_goal = call(
            app.clone(),
            schema_request("DELETE", &format!("{base}/goals/{goal_id}"), None),
        )
        .await;
        assert_eq!(deleted_goal.status(), StatusCode::OK);
        let goals = call(
            app.clone(),
            schema_request("GET", &format!("{base}/goals"), None),
        )
        .await;
        assert_eq!(body_json(goals).await["goals"].as_array().unwrap().len(), 0);
        let unknown_scope = call(
            app,
            schema_request("GET", "/api/scopes/no-such-scope/goals", None),
        )
        .await;
        assert_eq!(unknown_scope.status(), StatusCode::NOT_FOUND);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Blocks the first main call until released, then answers follow-up calls.
    struct GatedAssistant {
        calls: std::sync::Arc<std::sync::Mutex<usize>>,
        entered: std::sync::Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>,
        release: std::sync::Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>,
    }

    impl assistant::AssistantBackend for GatedAssistant {
        fn answer(
            &self,
            _system: &str,
            _history: &[assistant::AssistantMessage],
            _prompt: &str,
            _image: Option<&str>,
        ) -> Result<String, String> {
            let call = {
                let mut calls = self.calls.lock().expect("call count");
                let current = *calls;
                *calls += 1;
                current
            };
            if call == 0 {
                let (entered, entered_ready) = &*self.entered;
                *entered.lock().expect("entered flag") = true;
                entered_ready.notify_all();
                let (release, released) = &*self.release;
                let mut done = release.lock().expect("release flag");
                while !*done {
                    done = released.wait(done).expect("release wait");
                }
                return Ok("Initial partial output.".to_owned());
            }
            Ok("Steered answer.".to_owned())
        }
    }

    /// Deterministic backend returning queued replies and recording every prompt.
    struct ScriptedAssistant {
        replies:
            std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<Result<String, String>>>>,
        calls: std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>,
    }

    impl ScriptedAssistant {
        fn new(
            replies: Vec<Result<String, String>>,
        ) -> (
            Self,
            std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<Result<String, String>>>>,
            std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>,
        ) {
            let replies = std::sync::Arc::new(std::sync::Mutex::new(
                std::collections::VecDeque::from(replies),
            ));
            let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            (
                Self {
                    replies: std::sync::Arc::clone(&replies),
                    calls: std::sync::Arc::clone(&calls),
                },
                replies,
                calls,
            )
        }
    }

    impl assistant::AssistantBackend for ScriptedAssistant {
        fn answer(
            &self,
            system: &str,
            _history: &[assistant::AssistantMessage],
            prompt: &str,
            _image: Option<&str>,
        ) -> Result<String, String> {
            self.calls
                .lock()
                .expect("call log")
                .push((system.to_owned(), prompt.to_owned()));
            self.replies
                .lock()
                .expect("reply queue")
                .pop_front()
                .unwrap_or_else(|| Err("no scripted reply left".to_owned()))
        }
    }

    /// Returns main answers immediately and parks watcher wakes until released.
    struct BlockingWatcherAssistant {
        watcher_started: std::sync::Arc<std::sync::atomic::AtomicUsize>,
        release: std::sync::Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>,
    }

    impl assistant::AssistantBackend for BlockingWatcherAssistant {
        fn answer(
            &self,
            system: &str,
            _history: &[assistant::AssistantMessage],
            _prompt: &str,
            _image: Option<&str>,
        ) -> Result<String, String> {
            if system.contains("Watch supervisor role") {
                self.watcher_started
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let (lock, ready) = &*self.release;
                let mut released = lock.lock().expect("release flag");
                while !*released {
                    released = ready.wait(released).expect("release wait");
                }
                return Ok(
                    "{\"verdict\":\"complete\",\"rationale\":\"done\",\"findings\":[]}".to_owned(),
                );
            }
            Ok("Main answer done.".to_owned())
        }
    }

    /// Answers by role/prompt so detached watcher wakes can overlap queued turns.
    struct QueueFifoAssistant {
        calls: std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>,
    }

    impl assistant::AssistantBackend for QueueFifoAssistant {
        fn answer(
            &self,
            system: &str,
            _history: &[assistant::AssistantMessage],
            prompt: &str,
            _image: Option<&str>,
        ) -> Result<String, String> {
            self.calls
                .lock()
                .expect("call log")
                .push((system.to_owned(), prompt.to_owned()));
            if system.contains("Watch supervisor role") {
                let rationale = if system.contains("Watcher wat_a") {
                    "done A"
                } else {
                    "done B"
                };
                return Ok(format!(
                    "{{\"verdict\":\"complete\",\"rationale\":\"{rationale}\",\"findings\":[]}}"
                ));
            }
            if prompt.contains("Keep A going") {
                Ok("A continued.".to_owned())
            } else if prompt.contains("Keep B going") {
                Ok("B continued.".to_owned())
            } else {
                Ok("Mock assistant reply.".to_owned())
            }
        }
    }

    /// Releases a parked watcher backend even when a test assertion panics.
    struct WatcherReleaseGuard {
        release: std::sync::Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>,
    }

    impl WatcherReleaseGuard {
        fn release(&self) {
            let (lock, ready) = &*self.release;
            *lock.lock().expect("release flag") = true;
            ready.notify_all();
        }
    }

    impl Drop for WatcherReleaseGuard {
        fn drop(&mut self) {
            self.release();
        }
    }

    /// Backend that first attempts a mutation tool, then returns a final verdict.
    struct ToolAttemptAssistant {
        step: std::sync::atomic::AtomicUsize,
        advertised: std::sync::Mutex<Vec<String>>,
    }

    impl ToolAttemptAssistant {
        fn reply(&self, tools: &[Value]) -> assistant::BackendReply {
            let rendered = serde_json::to_string(tools).unwrap_or_default();
            self.advertised
                .lock()
                .expect("advertised log")
                .push(rendered);
            if self.step.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                assistant::BackendReply::ToolCalls {
                    reasoning: None,
                    text: "Trying to edit.".to_owned(),
                    calls: vec![assistant::NativeToolCall {
                        id: "call-write".to_owned(),
                        name: "workspace.write_file".to_owned(),
                        arguments: json!({
                            "path": "watcher-should-not-write.txt",
                            "content": "mutated",
                        }),
                    }],
                }
            } else {
                assistant::BackendReply::Text {
                    text: "{\"verdict\":\"complete\",\"rationale\":\"nothing to do\",\
                           \"findings\":[]}"
                        .to_owned(),
                    reasoning: None,
                }
            }
        }
    }

    impl assistant::AssistantBackend for ToolAttemptAssistant {
        fn answer(
            &self,
            _system: &str,
            _history: &[assistant::AssistantMessage],
            _prompt: &str,
            _image: Option<&str>,
        ) -> Result<String, String> {
            Err("native tool path expected".to_owned())
        }

        fn answer_with_tools_with_images(
            &self,
            _system: &str,
            _history: &[assistant::AssistantMessage],
            _prompt: &str,
            _image: Option<&str>,
            tools: &[Value],
            _images: &[String],
        ) -> Result<assistant::BackendReply, String> {
            Ok(self.reply(tools))
        }

        fn answer_with_tools_streaming_with_images(
            &self,
            _system: &str,
            _history: &[assistant::AssistantMessage],
            _prompt: &str,
            _image: Option<&str>,
            tools: &[Value],
            _images: &[String],
            _on_delta: &mut dyn FnMut(&str),
        ) -> Result<assistant::BackendReply, String> {
            Ok(self.reply(tools))
        }
    }

    /// Builds one stored watcher profile for the watcher integration tests.
    fn watcher_profile(
        id: &str,
        engine_id: &str,
        mode: &str,
        max_consecutive_turns: i64,
    ) -> fnscope_store::WatcherProfile {
        fnscope_store::WatcherProfile {
            id: id.to_owned(),
            name: format!("Watcher {id}"),
            enabled: true,
            engine_id: engine_id.to_owned(),
            model: None,
            thinking: None,
            instructions: "Keep the goal on track.".to_owned(),
            allowed_tools_json: "[]".to_owned(),
            mode: mode.to_owned(),
            countdown_seconds: 20,
            presence_aware: true,
            max_consecutive_turns,
            session_policy: "persistent".to_owned(),
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    /// Stores a watcher profile and enables it for one project scope.
    fn seed_watcher(
        state: &Arc<AppState>,
        project_scope: &str,
        profile: &fnscope_store::WatcherProfile,
    ) {
        let store = state.registry.store().expect("store");
        store
            .create_watcher_profile(profile)
            .expect("create watcher");
        store
            .set_watcher_scope_enabled(project_scope, &profile.id, true)
            .expect("enable watcher");
    }

    async fn wait_for_queued_turns(
        state: &AppState,
        project_key: &str,
        owner_key: &str,
        count: usize,
    ) {
        for _ in 0..300 {
            if state.turns.status(project_key, owner_key).queued.len() >= count {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("timed out waiting for {count} queued turn(s)");
    }

    /// Reads the JSON body for a GET request.
    async fn get_json(app: Router, uri: &str) -> (StatusCode, Value) {
        let response = call(
            app,
            Request::builder()
                .uri(uri)
                .body(Body::empty())
                .expect("valid GET request"),
        )
        .await;
        let status = response.status();
        (status, body_json(response).await)
    }

    #[tokio::test]
    async fn watcher_wakes_once_after_clean_final_and_findings_survive_reload() {
        let (assistant, _replies, calls) = ScriptedAssistant::new(vec![
            Ok("Main answer done.".to_owned()),
            Ok("{\"verdict\":\"continue\",\"rationale\":\"Goal still has work\",\
                 \"nextPrompt\":\"Keep going\",\"findings\":[{\"key\":\"goal-open\",\
                 \"severity\":\"warn\",\"title\":\"Goal still open\",\"detail\":\"Finish item two\"}]}"
                .to_owned()),
        ]);
        let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
        let app = build_router(Arc::clone(&state));
        let scope_id = state.registry.default_scope();
        let store = state.registry.store().expect("store");
        let profile = watcher_profile("wat_goal", "builtin", "nudge", 5);
        seed_watcher(&state, &scope_id, &profile);
        // A human ask starts a fresh streak, so the previous count must reset.
        store
            .record_watcher_scope_run(&scope_id, "wat_goal", Some("stale"), 2, Some("old"))
            .expect("seed previous turns");

        let response = call(
            app.clone(),
            assistant_request(
                &format!("/api/scopes/{scope_id}/assistant"),
                "target",
                "Work on the goal",
                Vec::new(),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_json(response).await["ok"], true);
        for _ in 0..250 {
            let calls_now = calls.lock().expect("calls").len();
            let row = store
                .get_watcher_scope_state(&scope_id, "wat_goal")
                .expect("state");
            if calls_now >= 2 && row.is_some_and(|row| row.consecutive_turns == 1) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }

        let recorded = calls.lock().expect("calls").clone();
        assert_eq!(recorded.len(), 2, "one main turn and one watcher wake");
        assert!(
            recorded[1].0.contains("Watch supervisor role"),
            "standing instructions belong in the ambient system slot: {}",
            recorded[1].0
        );
        assert!(
            recorded[1].1.contains("sealed clean") || recorded[1].1.contains("Watcher"),
            "watcher question reaches the model: {}",
            recorded[1].1
        );

        let row = store
            .get_watcher_scope_state(&scope_id, "wat_goal")
            .expect("state")
            .expect("row");
        assert_eq!(row.consecutive_turns, 1, "human turn reset the streak");
        assert!(row
            .last_finding
            .as_deref()
            .is_some_and(|text| text.contains("continue")));
        let agent_session_id = row
            .last_session_id
            .clone()
            .expect("watcher session recorded");
        let agent_session = store
            .get_agent_session(&scope_id, &agent_session_id)
            .expect("agent session")
            .expect("watcher row");
        assert_eq!(agent_session.session_kind, "watcher");
        assert_eq!(agent_session.owner_key.as_deref(), Some("watcher:wat_goal"));
        assert_eq!(agent_session.status, "completed");

        let scope = state.registry.scope(&scope_id).expect("scope");
        let assistant_session = store
            .get_assistant_session_for_owner(&session_scope_key(&scope), "watcher:wat_goal")
            .expect("assistant session")
            .expect("persistent watcher conversation");
        let messages = store
            .list_assistant_messages(&assistant_session.id, 20)
            .expect("messages");
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[1].status, "complete");
        assert_eq!(messages[0].origin.as_deref(), Some("watcher:wat_goal"));
        assert_eq!(messages[1].origin.as_deref(), Some("watcher:wat_goal"));

        let (status, findings) = get_json(
            app.clone(),
            &format!("/api/scopes/{scope_id}/findings?watcher=wat_goal"),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let rows = findings["findings"].as_array().expect("findings array");
        assert!(
            rows.iter().all(|row| row["watcherId"] == "wat_goal"),
            "the watcher filter must not leak another watcher's findings: {rows:?}"
        );
        let goal_open = rows
            .iter()
            .find(|row| row["key"] == "goal-open")
            .expect("model finding persisted");
        assert_eq!(goal_open["severity"], "warn");
        assert_eq!(goal_open["title"], "Goal still open");
        assert_eq!(goal_open["detail"], "Finish item two");

        // A fresh handle to the same database still sees the open finding.
        let reopened = fnscope_store::Store::open(dir.join("fnscope.db")).expect("reopen store");
        let persisted = reopened
            .list_open_findings(&scope_id, Some("wat_goal"))
            .expect("persisted findings");
        assert_eq!(
            persisted.len(),
            rows.len(),
            "reload returns the same open finding set"
        );
        assert!(persisted
            .iter()
            .any(|finding| finding.finding_key == "goal-open"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn slow_watcher_wake_does_not_hold_the_completed_main_turn() {
        let watcher_started = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let release = Arc::new((std::sync::Mutex::new(false), std::sync::Condvar::new()));
        let backend = Arc::new(BlockingWatcherAssistant {
            watcher_started: Arc::clone(&watcher_started),
            release: Arc::clone(&release),
        });
        let guard = WatcherReleaseGuard {
            release: Arc::clone(&release),
        };
        let (state, _root, dir) = assistant_store_state(Some(backend));
        let app = build_router(Arc::clone(&state));
        let scope_id = state.registry.default_scope();
        let profile = watcher_profile("wat_slow", "builtin", "nudge", 5);
        seed_watcher(&state, &scope_id, &profile);

        let first = tokio::time::timeout(
            Duration::from_secs(3),
            call(
                app.clone(),
                assistant_request(
                    &format!("/api/scopes/{scope_id}/assistant"),
                    "target",
                    "First question",
                    Vec::new(),
                ),
            ),
        )
        .await
        .expect("assistant response must not wait for a blocked watcher wake");
        assert_eq!(first.status(), StatusCode::OK);
        assert_eq!(body_json(first).await["ok"], true);

        for _ in 0..100 {
            if watcher_started.load(std::sync::atomic::Ordering::SeqCst) == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(
            watcher_started.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "the detached watcher wake should be running"
        );

        let scope = state.registry.scope(&scope_id).expect("scope").clone();
        let main_key = session_scope_key(&scope);
        assert!(
            state.turns.status(&main_key, "main").active_turn.is_none(),
            "the first turn must release its main lease before watcher wakes finish"
        );

        let second = tokio::time::timeout(
            Duration::from_secs(3),
            call(
                app.clone(),
                assistant_request(
                    &format!("/api/scopes/{scope_id}/assistant"),
                    "target",
                    "Second question",
                    Vec::new(),
                ),
            ),
        )
        .await
        .expect("second assistant response must not wait for a blocked watcher wake");
        assert_eq!(second.status(), StatusCode::OK);

        guard.release();
        for _ in 0..200 {
            let watcher_lane = state.turns.status(&main_key, "watcher:wat_slow");
            if watcher_started.load(std::sync::atomic::Ordering::SeqCst) >= 2
                && watcher_lane.active_turn.is_none()
                && watcher_lane.queued.is_empty()
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(
            watcher_started.load(std::sync::atomic::Ordering::SeqCst) >= 2,
            "both completed seals should wake the watcher"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn overlapping_assistant_turns_return_conflict_before_archiving() {
        let prompts = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (state, _root, dir) = assistant_store_state(Some(Arc::new(MockAssistant {
            prompts: Arc::clone(&prompts),
        })));
        let app = build_router(Arc::clone(&state));
        let scope_id = state.registry.default_scope();
        let scope = state.registry.scope(&scope_id).expect("scope").clone();
        let lease = state
            .turns
            .start_human(&session_scope_key(&scope), "main", None)
            .await
            .expect("pre-acquired session lease");

        let response = call(
            app.clone(),
            assistant_request(
                &format!("/api/scopes/{scope_id}/assistant"),
                "target",
                "Work on the goal",
                Vec::new(),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::CONFLICT);
        let store = state.registry.store().expect("store");
        assert!(store
            .get_assistant_session(&session_scope_key(&scope))
            .expect("session lookup")
            .is_none());
        assert!(prompts.lock().expect("prompts").is_empty());

        drop(lease);
        let response = call(
            app,
            assistant_request(
                &format!("/api/scopes/{scope_id}/assistant"),
                "target",
                "Work on the goal",
                Vec::new(),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(prompts.lock().expect("prompts").len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn watcher_turn_limit_blocks_automatic_wake_without_calling_model() {
        let (assistant, _replies, calls) = ScriptedAssistant::new(Vec::new());
        let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
        let scope_id = state.registry.default_scope();
        let store = state.registry.store().expect("store");
        let profile = watcher_profile("wat_cap", "builtin", "nudge", 1);
        seed_watcher(&state, &scope_id, &profile);
        store
            .record_watcher_scope_run(&scope_id, "wat_cap", None, 1, Some("prior"))
            .expect("seed turn cap");

        let scope = state.registry.scope(&scope_id).expect("scope").clone();
        wake_watchers_after_final(&state, &scope, "The turn sealed clean.").await;

        assert!(
            calls.lock().expect("calls").is_empty(),
            "cap must block before any model spend"
        );
        let findings = store
            .list_open_findings(&scope_id, Some("wat_cap"))
            .expect("findings");
        assert!(findings.iter().any(|finding| {
            finding.finding_key == watchers::TURN_LIMIT_KEY && finding.severity == "error"
        }));
        let row = store
            .get_watcher_scope_state(&scope_id, "wat_cap")
            .expect("state")
            .expect("row");
        assert_eq!(
            row.consecutive_turns, 1,
            "a blocked wake must not count a turn"
        );
        assert!(row
            .last_finding
            .as_deref()
            .is_some_and(|text| text.contains("maxConsecutiveTurns")));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn watcher_auto_continue_dispatches_with_origin_after_countdown() {
        let (assistant, _replies, calls) = ScriptedAssistant::new(vec![
            Ok("Main answer done.".to_owned()),
            Ok(
                "{\"verdict\":\"continue\",\"rationale\":\"Goal still has work\",\
                 \"nextPrompt\":\"Keep going\",\"findings\":[]}"
                    .to_owned(),
            ),
            Ok("Auto continued.".to_owned()),
            Ok(
                "{\"verdict\":\"complete\",\"rationale\":\"Goal complete\",\"findings\":[]}"
                    .to_owned(),
            ),
        ]);
        let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
        let app = build_router(Arc::clone(&state));
        let scope_id = state.registry.default_scope();
        let store = state.registry.store().expect("store");
        let mut profile = watcher_profile("wat_auto", "builtin", "auto_continue", 5);
        profile.countdown_seconds = 0;
        seed_watcher(&state, &scope_id, &profile);

        let response = call(
            app.clone(),
            assistant_request(
                &format!("/api/scopes/{scope_id}/assistant"),
                "target",
                "Work on the goal",
                Vec::new(),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_json(response).await["ok"], true);

        let scope = state.registry.scope(&scope_id).expect("scope").clone();
        let session_key = session_scope_key(&scope);
        let main_id = store
            .get_assistant_session(&session_key)
            .expect("session")
            .expect("main session")
            .id;
        let mut messages = Vec::new();
        let mut turns;
        for _ in 0..250 {
            messages = store
                .list_assistant_messages(&main_id, 20)
                .expect("messages");
            let calls_now = calls.lock().expect("calls").len();
            turns = store
                .get_watcher_scope_state(&scope_id, "wat_auto")
                .expect("state")
                .map(|row| row.consecutive_turns)
                .unwrap_or(0);
            if messages.len() == 4
                && messages[3].status == "complete"
                && calls_now == 4
                && turns == 2
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert_eq!(
            messages.len(),
            4,
            "auto-continue adds one user and one assistant turn"
        );
        let recorded = calls.lock().expect("calls").clone();
        assert_eq!(
            recorded.len(),
            4,
            "main answer, watcher wake, auto-continue answer, follow-up wake"
        );
        assert!(
            recorded[2].1.contains("Keep going"),
            "auto-continue sends nextPrompt through the normal answer path: {}",
            recorded[2].1
        );
        assert_eq!(messages[2].role, "user");
        assert_eq!(messages[2].content, "Keep going");
        assert_eq!(messages[2].origin.as_deref(), Some("watcher:wat_auto"));
        assert_eq!(messages[3].role, "assistant");
        assert_eq!(messages[3].content, "Auto continued.");
        assert_eq!(messages[3].origin.as_deref(), Some("watcher:wat_auto"));
        assert_eq!(
            messages[0].origin, None,
            "the human turn has no origin stamp"
        );
        assert_eq!(messages[1].origin, None);

        let row = store
            .get_watcher_scope_state(&scope_id, "wat_auto")
            .expect("state")
            .expect("row");
        assert_eq!(
            row.consecutive_turns, 2,
            "watcher-origin continuations keep the streak so the cap can fire"
        );
        assert!(row
            .last_finding
            .as_deref()
            .is_some_and(|text| text.contains("complete")));

        let (status, watchers) =
            get_json(app.clone(), &format!("/api/scopes/{scope_id}/watchers")).await;
        assert_eq!(status, StatusCode::OK);
        let rows = watchers["watchers"].as_array().expect("watchers");
        assert!(
            rows[0].get("countdown").is_none(),
            "countdown cleared after dispatch"
        );
        assert!(rows[0].get("stop").is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn watcher_auto_continue_dispatches_nudge_with_origin_after_countdown() {
        let (assistant, _replies, calls) = ScriptedAssistant::new(vec![
            Ok("Main answer done.".to_owned()),
            Ok(
                "{\"verdict\":\"nudge\",\"rationale\":\"Warnings need review\",\
                 \"nextPrompt\":\"Review the warnings\",\
                 \"findings\":[{\"key\":\"warn-1\",\"severity\":\"warn\",\
                 \"title\":\"Open warning\",\"detail\":\"Needs review\"}]}"
                    .to_owned(),
            ),
            Ok("Nudge continued.".to_owned()),
            Ok(
                "{\"verdict\":\"complete\",\"rationale\":\"Goal complete\",\"findings\":[]}"
                    .to_owned(),
            ),
        ]);
        let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
        let app = build_router(Arc::clone(&state));
        let scope_id = state.registry.default_scope();
        let store = state.registry.store().expect("store");
        let mut profile = watcher_profile("wat_nudge", "builtin", "auto_continue", 5);
        profile.countdown_seconds = 0;
        seed_watcher(&state, &scope_id, &profile);

        let response = call(
            app.clone(),
            assistant_request(
                &format!("/api/scopes/{scope_id}/assistant"),
                "target",
                "Work on the goal",
                Vec::new(),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_json(response).await["ok"], true);

        let scope = state.registry.scope(&scope_id).expect("scope").clone();
        let session_key = session_scope_key(&scope);
        let main_id = store
            .get_assistant_session(&session_key)
            .expect("session")
            .expect("main session")
            .id;
        let mut messages = Vec::new();
        let mut turns;
        for _ in 0..250 {
            messages = store
                .list_assistant_messages(&main_id, 20)
                .expect("messages");
            turns = store
                .get_watcher_scope_state(&scope_id, "wat_nudge")
                .expect("state")
                .map(|row| row.consecutive_turns)
                .unwrap_or(0);
            if messages.len() == 4
                && messages[3].status == "complete"
                && calls.lock().expect("calls").len() == 4
                && turns == 2
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert_eq!(messages.len(), 4, "a nudge can auto-continue");
        assert_eq!(
            calls.lock().expect("calls").len(),
            4,
            "main answer, nudge wake, auto-continue answer, follow-up wake"
        );
        assert!(
            calls.lock().expect("calls")[2]
                .1
                .contains("Review the warnings"),
            "auto-continue dispatches the nudge nextPrompt"
        );
        assert_eq!(messages[2].role, "user");
        assert_eq!(messages[2].content, "Review the warnings");
        assert_eq!(messages[2].origin.as_deref(), Some("watcher:wat_nudge"));
        assert_eq!(messages[3].role, "assistant");
        assert_eq!(messages[3].content, "Nudge continued.");
        assert_eq!(messages[3].origin.as_deref(), Some("watcher:wat_nudge"));
        let (_, listed) = get_json(app.clone(), &format!("/api/scopes/{scope_id}/watchers")).await;
        let row = &listed["watchers"][0];
        assert!(row.get("countdown").is_none());
        assert!(row.get("stop").is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn watcher_repeated_auto_prompt_halts_instead_of_continuing() {
        let repeated = Ok(
            "{\"verdict\":\"nudge\",\"rationale\":\"Open gaps remain\",             \"nextPrompt\":\"Continue with graph change review\",\"findings\":[]}"
                .to_owned(),
        );
        let (assistant, _replies, calls) = ScriptedAssistant::new(vec![
            Ok("Main answer done.".to_owned()),
            repeated.clone(),
            Ok("Auto continued.".to_owned()),
            repeated,
        ]);
        let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
        let app = build_router(Arc::clone(&state));
        let scope_id = state.registry.default_scope();
        let store = state.registry.store().expect("store");
        let mut profile = watcher_profile("wat_repeat", "builtin", "auto_continue", 5);
        profile.countdown_seconds = 0;
        seed_watcher(&state, &scope_id, &profile);

        let response = call(
            app.clone(),
            assistant_request(
                &format!("/api/scopes/{scope_id}/assistant"),
                "target",
                "Work on the goal",
                Vec::new(),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_json(response).await["ok"], true);

        let scope = state.registry.scope(&scope_id).expect("scope").clone();
        let session_key = session_scope_key(&scope);
        let main_id = store
            .get_assistant_session(&session_key)
            .expect("session")
            .expect("main session")
            .id;
        let mut messages = Vec::new();
        let mut turns;
        for _ in 0..250 {
            messages = store
                .list_assistant_messages(&main_id, 20)
                .expect("messages");
            turns = store
                .get_watcher_scope_state(&scope_id, "wat_repeat")
                .expect("state")
                .map(|row| row.consecutive_turns)
                .unwrap_or(0);
            if messages.len() == 4
                && messages[3].status == "complete"
                && calls.lock().expect("calls").len() == 4
                && turns == 2
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
        assert_eq!(
            calls.lock().expect("calls").len(),
            4,
            "the repeated prompt must not dispatch another automatic turn"
        );
        assert_eq!(messages.len(), 4);
        assert_eq!(messages[2].content, "Continue with graph change review");
        let row = store
            .get_watcher_scope_state(&scope_id, "wat_repeat")
            .expect("state")
            .expect("row");
        assert_eq!(row.consecutive_turns, 2);
        assert!(row
            .last_finding
            .as_deref()
            .is_some_and(|text| text.contains("repeated the same next prompt")));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn watcher_countdown_pauses_on_activity_and_controls_stop_it() {
        let continue_reply = Ok(
            "{\"verdict\":\"continue\",\"rationale\":\"Goal still has work\",\
             \"nextPrompt\":\"Keep going\",\"findings\":[]}"
                .to_owned(),
        );
        let (assistant, _replies, calls) = ScriptedAssistant::new(vec![
            Ok("Main answer done.".to_owned()),
            continue_reply.clone(),
            continue_reply,
        ]);
        let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
        let app = build_router(Arc::clone(&state));
        let scope_id = state.registry.default_scope();
        for id in ["wat_a", "wat_b"] {
            let mut profile = watcher_profile(id, "builtin", "auto_continue", 5);
            profile.countdown_seconds = 30;
            seed_watcher(&state, &scope_id, &profile);
        }

        let response = call(
            app.clone(),
            assistant_request(
                &format!("/api/scopes/{scope_id}/assistant"),
                "target",
                "Work on the goal",
                Vec::new(),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_json(response).await["ok"], true);

        let mut listed = Value::Null;
        for _ in 0..250 {
            let (status, current) =
                get_json(app.clone(), &format!("/api/scopes/{scope_id}/watchers")).await;
            if status == StatusCode::OK
                && current["watchers"].as_array().is_some_and(|rows| {
                    rows.len() == 2
                        && rows
                            .iter()
                            .all(|row| row["countdown"]["state"] == "running")
                })
            {
                listed = current;
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let rows = listed["watchers"].as_array().expect("watchers");
        assert_eq!(rows.len(), 2);
        for row in rows {
            assert_eq!(row["countdown"]["state"], "running");
            assert_eq!(row["countdown"]["totalSeconds"], 30);
            assert_eq!(row["countdown"]["prompt"], "Keep going");
            let remaining = row["countdown"]["remainingSeconds"]
                .as_i64()
                .expect("remaining seconds");
            assert!(remaining > 0 && remaining <= 30);
            assert!(row.get("stop").is_none());
        }

        let response = call(
            app.clone(),
            ai_request(
                "POST",
                &format!("/api/scopes/{scope_id}/assistant/activity"),
                json!({ "kind": "typing" }),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let pong = body_json(response).await;
        assert_eq!(pong["ok"], true);
        assert_eq!(pong["paused"], 2, "activity pauses both running countdowns");

        let (_, paused) = get_json(app.clone(), &format!("/api/scopes/{scope_id}/watchers")).await;
        let rows = paused["watchers"].as_array().expect("watchers");
        let mut frozen = None;
        for row in rows {
            assert_eq!(row["countdown"]["state"], "paused");
            assert_eq!(row["stop"]["reason"], "activity");
            let remaining = row["countdown"]["remainingSeconds"]
                .as_i64()
                .expect("remaining seconds");
            assert!(remaining > 0 && remaining <= 30);
            frozen = Some(remaining);
        }
        tokio::time::sleep(std::time::Duration::from_millis(60)).await;
        let (_, still) = get_json(app.clone(), &format!("/api/scopes/{scope_id}/watchers")).await;
        assert_eq!(
            still["watchers"][0]["countdown"]["remainingSeconds"].as_i64(),
            frozen,
            "a paused countdown keeps its frozen remaining time"
        );

        let response = call(
            app.clone(),
            ai_request(
                "POST",
                &format!("/api/scopes/{scope_id}/watchers/wat_a/countdown"),
                json!({ "action": "resume" }),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let resumed = body_json(response).await;
        assert_eq!(resumed["countdown"]["state"], "running");
        assert!(
            resumed["countdown"]["remainingSeconds"]
                .as_i64()
                .unwrap_or(0)
                > 0
        );

        let response = call(
            app.clone(),
            ai_request(
                "POST",
                &format!("/api/scopes/{scope_id}/watchers/wat_a/countdown"),
                json!({ "action": "take_over" }),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let taken = body_json(response).await;
        assert_eq!(taken["ok"], true);
        assert_eq!(taken["prompt"], "Keep going");

        let response = call(
            app.clone(),
            ai_request(
                "POST",
                &format!("/api/scopes/{scope_id}/watchers/wat_b/countdown"),
                json!({ "action": "cancel" }),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_json(response).await["ok"], true);

        let (_, after) = get_json(app.clone(), &format!("/api/scopes/{scope_id}/watchers")).await;
        for row in after["watchers"].as_array().expect("watchers") {
            let id = row["profile"]["id"].as_str().expect("id");
            assert!(row.get("countdown").is_none(), "{id} countdown is cleared");
            let expected = if id == "wat_a" {
                "take_over"
            } else {
                "cancelled"
            };
            assert_eq!(row["stop"]["reason"], expected, "{id} wakes the human");
            assert!(!row["stop"]["message"].as_str().unwrap_or("").is_empty());
        }

        tokio::time::sleep(std::time::Duration::from_millis(60)).await;
        assert_eq!(
            calls.lock().expect("calls").len(),
            3,
            "paused, taken-over and cancelled countdowns never dispatch"
        );

        let response = call(
            app.clone(),
            ai_request(
                "POST",
                &format!("/api/scopes/{scope_id}/assistant/activity"),
                json!({}),
            ),
        )
        .await;
        assert_eq!(body_json(response).await["paused"], 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn watcher_halt_vetoes_other_auto_continue_countdowns() {
        let (assistant, _replies, calls) = ScriptedAssistant::new(vec![
            Ok("Main answer done.".to_owned()),
            Ok(
                "{\"verdict\":\"continue\",\"rationale\":\"Goal still has work\",\
                 \"nextPrompt\":\"Keep going\",\"findings\":[]}"
                    .to_owned(),
            ),
            Ok("{\"verdict\":\"halt\",\"rationale\":\"Blocking problem\",\
                 \"nextPrompt\":\"Should never run\",\"findings\":[]}"
                .to_owned()),
        ]);
        let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
        let app = build_router(Arc::clone(&state));
        let scope_id = state.registry.default_scope();
        let store = state.registry.store().expect("store");
        for id in ["wat_continue", "wat_halt"] {
            let mut profile = watcher_profile(id, "builtin", "auto_continue", 5);
            profile.countdown_seconds = 0;
            seed_watcher(&state, &scope_id, &profile);
        }

        let response = call(
            app.clone(),
            assistant_request(
                &format!("/api/scopes/{scope_id}/assistant"),
                "target",
                "Work on the goal",
                Vec::new(),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_json(response).await["ok"], true);

        let mut listed = Value::Null;
        for _ in 0..250 {
            let (status, current) =
                get_json(app.clone(), &format!("/api/scopes/{scope_id}/watchers")).await;
            if status == StatusCode::OK
                && current["watchers"].as_array().is_some_and(|rows| {
                    rows.len() == 2
                        && rows.iter().all(|row| {
                            row.get("countdown").is_none() && row["stop"]["reason"] == "halt"
                        })
                })
            {
                listed = current;
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let rows = listed["watchers"].as_array().expect("watchers");
        assert_eq!(rows.len(), 2);
        for row in rows {
            assert!(
                row.get("countdown").is_none(),
                "halt vetoes every countdown"
            );
            assert_eq!(row["stop"]["reason"], "halt");
            assert!(!row["stop"]["message"].as_str().unwrap_or("").is_empty());
        }

        tokio::time::sleep(std::time::Duration::from_millis(80)).await;
        assert_eq!(
            calls.lock().expect("calls").len(),
            3,
            "a halt from the same seal prevents any auto-continue dispatch"
        );
        let scope = state.registry.scope(&scope_id).expect("scope");
        let main_id = store
            .get_assistant_session(&session_scope_key(&scope))
            .expect("session")
            .expect("main session")
            .id;
        let messages = store
            .list_assistant_messages(&main_id, 20)
            .expect("messages");
        assert_eq!(
            messages.len(),
            2,
            "only the human turn and its answer exist"
        );
        assert!(messages.iter().all(|message| message.origin.is_none()));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn watchers_wake_in_deterministic_profile_order() {
        let (assistant, _replies, calls) = ScriptedAssistant::new(vec![
            Ok("Main answer done.".to_owned()),
            Ok(
                "{\"verdict\":\"complete\",\"rationale\":\"first done\",\"findings\":[]}"
                    .to_owned(),
            ),
            Ok(
                "{\"verdict\":\"complete\",\"rationale\":\"second done\",\"findings\":[]}"
                    .to_owned(),
            ),
        ]);
        let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
        let app = build_router(Arc::clone(&state));
        let scope_id = state.registry.default_scope();
        let mut first = watcher_profile("z_first", "builtin", "audit_only", 5);
        first.name = "Order First".to_owned();
        first.created_at = "2026-01-01T00:00:00Z".to_owned();
        first.updated_at = first.created_at.clone();
        let mut second = watcher_profile("a_second", "builtin", "audit_only", 5);
        second.name = "Order Second".to_owned();
        second.created_at = "2026-01-02T00:00:00Z".to_owned();
        second.updated_at = second.created_at.clone();
        // Insert the later watcher first; ordering must follow created_at, then id.
        seed_watcher(&state, &scope_id, &second);
        seed_watcher(&state, &scope_id, &first);
        let store = state.registry.store().expect("store");
        let ids: Vec<String> = store
            .list_watcher_profiles()
            .expect("profiles")
            .into_iter()
            .map(|profile| profile.id)
            .collect();
        assert_eq!(ids, vec!["z_first".to_owned(), "a_second".to_owned()]);

        let response = call(
            app,
            assistant_request(
                &format!("/api/scopes/{scope_id}/assistant"),
                "target",
                "Work on the goal",
                Vec::new(),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_json(response).await["ok"], true);
        for _ in 0..250 {
            if calls.lock().expect("calls").len() >= 3 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let recorded = calls.lock().expect("calls").clone();
        assert_eq!(recorded.len(), 3, "main turn plus two watcher wakes");
        assert!(recorded[1].0.contains("Order First"), "{:?}", recorded[1].0);
        assert!(
            recorded[2].0.contains("Order Second"),
            "{:?}",
            recorded[2].0
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn external_adapter_watcher_requires_read_only_manifest_and_passes_policy() {
        use std::os::unix::fs::PermissionsExt;

        let (assistant, _replies, _calls) =
            ScriptedAssistant::new(vec![Ok("Main answer done.".to_owned())]);
        let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
        let app = build_router(Arc::clone(&state));
        let scope_id = state.registry.default_scope();
        let engines = state.engines.engines_dir().to_path_buf();
        std::fs::create_dir_all(&engines).expect("engines dir");
        let script = dir.join("watcher-adapter.sh");
        std::fs::write(
            &script,
            r#"#!/bin/sh
read line
case "$line" in
  *'"readOnly":true'*) ;;
  *) printf '%s\n' '{"type":"final","content":"{\"verdict\":\"halt\",\"rationale\":\"bad readOnly\",\"findings\":[]}"}'; exit 0;;
esac
case "$line" in
  *'"allowedTools":["workspace.read_file"]'*) ;;
  *) printf '%s\n' '{"type":"final","content":"{\"verdict\":\"halt\",\"rationale\":\"bad allowedTools\",\"findings\":[]}"}'; exit 0;;
esac
case "$line" in
  *'"mcpUrl":"http://127.0.0.1:'*'?watcher=wat_ext"'*) ;;
  *) printf '%s\n' '{"type":"final","content":"{\"verdict\":\"halt\",\"rationale\":\"bad mcpUrl\",\"findings\":[]}"}'; exit 0;;
esac
printf '%s\n' '{"type":"final","content":"{\"verdict\":\"complete\",\"rationale\":\"all good\",\"findings\":[]}"}'
"#,
        )
        .expect("write adapter");
        let mut permissions = std::fs::metadata(&script).expect("meta").permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&script, permissions).expect("chmod");
        std::fs::write(
            engines.join("mock_ext.json"),
            json!({
                "id": "mock_ext",
                "name": "Mock Read-only Adapter",
                "command": script.to_string_lossy(),
                "args": [],
                "protocol": "fnscope-agent-v1",
                "capabilities": { "readOnly": true }
            })
            .to_string(),
        )
        .expect("write compliant manifest");
        let marker = dir.join("noncompliant-ran");
        let bad_script = dir.join("bad-adapter.sh");
        std::fs::write(
            &bad_script,
            format!(
                "#!/bin/sh\ntouch '{}'\nprintf '%s\\n' '{{\"type\":\"final\",\"content\":\"{{\\\"verdict\\\":\\\"complete\\\",\\\"rationale\\\":\\\"ran\\\",\\\"findings\\\":[]}}\"}}'\n",
                marker.display()
            ),
        )
        .expect("write bad adapter");
        let mut permissions = std::fs::metadata(&bad_script).expect("meta").permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&bad_script, permissions).expect("chmod bad");
        std::fs::write(
            engines.join("mock_no_ro.json"),
            json!({
                "id": "mock_no_ro",
                "name": "Mock Ignoring Read-only",
                "command": bad_script.to_string_lossy(),
                "args": [],
                "protocol": "fnscope-agent-v1"
            })
            .to_string(),
        )
        .expect("write noncompliant manifest");
        state.engines.refresh_manifests();

        let mut compliant = watcher_profile("wat_ext", "mock_ext", "audit_only", 5);
        compliant.allowed_tools_json = json!(["workspace.read_file"]).to_string();
        seed_watcher(&state, &scope_id, &compliant);
        let response = call(
            app.clone(),
            ai_request(
                "POST",
                &format!("/api/scopes/{scope_id}/watchers/wat_ext/run"),
                json!({}),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let run = body_json(response).await;
        assert_eq!(run["verdict"], "complete", "{run}");
        assert_eq!(run["rationale"], "all good", "{run}");
        let session_id = run["sessionId"].as_str().expect("watcher session id");
        let store = state.registry.store().expect("store");
        let sessions = store
            .list_agent_sessions(&scope_id)
            .expect("agent sessions");
        assert!(
            sessions
                .iter()
                .any(|session| session.id == session_id && session.engine_id == "mock_ext"),
            "watcher session records the external engine id: {sessions:?}"
        );

        let noncompliant = watcher_profile("wat_no_ro", "mock_no_ro", "audit_only", 5);
        seed_watcher(&state, &scope_id, &noncompliant);
        let response = call(
            app,
            ai_request(
                "POST",
                &format!("/api/scopes/{scope_id}/watchers/wat_no_ro/run"),
                json!({}),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let blocked = body_json(response).await;
        assert_eq!(blocked["verdict"], "halt", "{blocked}");
        assert!(blocked["rationale"]
            .as_str()
            .is_some_and(|text| text.contains("readOnly")));
        assert!(blocked["findings"]
            .as_array()
            .expect("findings")
            .iter()
            .any(|finding| finding["key"] == watchers::ENGINE_BLOCKED_KEY));
        assert!(
            !marker.exists(),
            "an adapter without readOnly support must not be spawned"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn watcher_mcp_query_enforces_read_only_allowlist() {
        let (assistant, _replies, _calls) = ScriptedAssistant::new(Vec::new());
        let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
        let app = build_router(Arc::clone(&state));
        let scope_id = state.registry.default_scope();
        let mut profile = watcher_profile("wat_mcp_policy", "builtin", "audit_only", 5);
        profile.allowed_tools_json = json!(["workspace.list_dir"]).to_string();
        seed_watcher(&state, &scope_id, &profile);

        let denied = call(
            app.clone(),
            ai_request(
                "POST",
                &format!("/api/scopes/{scope_id}/agent/mcp?watcher=wat_mcp_policy"),
                json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "tools/call",
                    "params": {
                        "name": "workspace.write_file",
                        "arguments": { "path": "watcher-write.txt", "content": "bad" }
                    }
                }),
            ),
        )
        .await;
        assert_eq!(denied.status(), StatusCode::OK);
        let denied = body_json(denied).await;
        assert_eq!(denied["result"]["isError"], true, "{denied}");
        let scope = state.registry.scope(&scope_id).expect("scope");
        assert!(!std::path::Path::new(&scope.scan_root)
            .join("watcher-write.txt")
            .exists());

        let allowed = call(
            app,
            ai_request(
                "POST",
                &format!("/api/scopes/{scope_id}/agent/mcp?watcher=wat_mcp_policy"),
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/call",
                    "params": {
                        "name": "workspace.list_dir",
                        "arguments": { "path": "." }
                    }
                }),
            ),
        )
        .await;
        assert_eq!(allowed.status(), StatusCode::OK);
        let allowed = body_json(allowed).await;
        assert_eq!(allowed["result"]["isError"], false, "{allowed}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn watcher_manual_run_preserves_enablement_streak_cancels_countdown_and_clears_stop() {
        let complete =
            Ok("{\"verdict\":\"complete\",\"rationale\":\"All clear\",\"findings\":[]}".to_owned());
        let (assistant, _replies, _calls) =
            ScriptedAssistant::new(vec![complete.clone(), complete]);
        let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
        let app = build_router(Arc::clone(&state));
        let scope_id = state.registry.default_scope();
        let store = state.registry.store().expect("store");

        let off_profile = watcher_profile("wat_off", "builtin", "nudge", 5);
        store
            .create_watcher_profile(&off_profile)
            .expect("create off profile");
        let on_profile = watcher_profile("wat_on", "builtin", "auto_continue", 5);
        seed_watcher(&state, &scope_id, &on_profile);
        store
            .record_watcher_scope_run(&scope_id, "wat_on", Some("old_session"), 2, Some("old"))
            .expect("seed streak");
        state
            .watcher_presence
            .schedule(&scope_id, &on_profile, "stale prompt", 30);
        state
            .watcher_presence
            .record_stop(&scope_id, "wat_on", "turn_limit", "stale stop");
        let blocked_profile = watcher_profile("wat_blocked", "missing_engine", "nudge", 5);
        store
            .create_watcher_profile(&blocked_profile)
            .expect("create blocked profile");

        let response = call(
            app.clone(),
            ai_request(
                "POST",
                &format!("/api/scopes/{scope_id}/watchers/wat_off/run"),
                json!({}),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_json(response).await["verdict"], "complete");
        let off_state = store
            .get_watcher_scope_state(&scope_id, "wat_off")
            .expect("state")
            .expect("row");
        assert!(
            !off_state.enabled,
            "a manual check must not enable an off watcher"
        );
        assert_eq!(off_state.consecutive_turns, 0);
        assert!(off_state.last_session_id.is_some());
        assert!(off_state
            .last_finding
            .as_deref()
            .is_some_and(|text| text.contains("complete")));

        let response = call(
            app.clone(),
            ai_request(
                "POST",
                &format!("/api/scopes/{scope_id}/watchers/wat_on/run"),
                json!({}),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_json(response).await["verdict"], "complete");
        let on_state = store
            .get_watcher_scope_state(&scope_id, "wat_on")
            .expect("state")
            .expect("row");
        assert!(
            on_state.enabled,
            "manual check keeps an enabled watcher enabled"
        );
        assert_eq!(
            on_state.consecutive_turns, 2,
            "manual check leaves the automatic streak unchanged"
        );
        let (countdowns, stops) = state.watcher_presence.snapshot(&scope_id);
        assert!(
            !countdowns.contains_key("wat_on"),
            "manual check cancels that watcher's pending countdown"
        );
        assert!(
            !stops.contains_key("wat_on"),
            "a successful manual check clears the stop/cancel notice"
        );

        let response = call(
            app,
            ai_request(
                "POST",
                &format!("/api/scopes/{scope_id}/watchers/wat_blocked/run"),
                json!({}),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_json(response).await["verdict"], "halt");
        let blocked_state = store
            .get_watcher_scope_state(&scope_id, "wat_blocked")
            .expect("state")
            .expect("row");
        assert!(
            !blocked_state.enabled,
            "a blocked manual check must not enable the watcher either"
        );
        assert_eq!(blocked_state.consecutive_turns, 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn watcher_auto_continues_queue_fifo_while_main_conversation_is_busy() {
        let calls = Arc::new(std::sync::Mutex::new(Vec::new()));
        let assistant = QueueFifoAssistant {
            calls: Arc::clone(&calls),
        };
        let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
        let scope_id = state.registry.default_scope();
        let scope = state.registry.scope(&scope_id).expect("scope").clone();
        let project_key = session_scope_key(&scope);
        let store = state.registry.store().expect("store");
        for id in ["wat_a", "wat_b"] {
            let mut profile = watcher_profile(id, "builtin", "auto_continue", 5);
            profile.countdown_seconds = 300;
            seed_watcher(&state, &scope_id, &profile);
        }

        let busy = state
            .turns
            .start_human(&project_key, "main", None)
            .await
            .expect("hold main conversation");
        let first = tokio::spawn({
            let state = Arc::clone(&state);
            let scope_id = scope_id.clone();
            async move {
                dispatch_watcher_auto_continue(&state, &scope_id, "wat_a", "Keep A going").await;
            }
        });
        let second = tokio::spawn({
            let state = Arc::clone(&state);
            let scope_id = scope_id.clone();
            async move {
                dispatch_watcher_auto_continue(&state, &scope_id, "wat_b", "Keep B going").await;
            }
        });
        wait_for_queued_turns(&state, &project_key, "main", 2).await;
        let status = state.turns.status(&project_key, "main");
        assert_eq!(
            status.active_turn.as_ref().map(|turn| turn.id.as_str()),
            Some(busy.id())
        );
        assert_eq!(status.queued.len(), 2);
        assert!(
            !first.is_finished(),
            "first watcher waits for main to be idle"
        );
        assert!(
            !second.is_finished(),
            "second watcher waits behind the first"
        );

        busy.finish("completed", None);
        drop(busy);
        tokio::time::timeout(Duration::from_secs(10), async {
            let _ = first.await.expect("first dispatch join");
            let _ = second.await.expect("second dispatch join");
        })
        .await
        .expect("queued watcher auto-continues should finish");

        let main_id = store
            .get_assistant_session(&project_key)
            .expect("session")
            .expect("main session")
            .id;
        let messages = store
            .list_assistant_messages(&main_id, 20)
            .expect("messages");
        assert_eq!(messages.len(), 4, "both queued watchers archived turns");
        assert_eq!(messages[0].content, "Keep A going");
        assert_eq!(messages[0].origin.as_deref(), Some("watcher:wat_a"));
        assert_eq!(messages[1].content, "A continued.");
        assert_eq!(messages[1].origin.as_deref(), Some("watcher:wat_a"));
        assert_eq!(messages[2].content, "Keep B going");
        assert_eq!(messages[2].origin.as_deref(), Some("watcher:wat_b"));
        assert_eq!(messages[3].content, "B continued.");
        assert_eq!(messages[3].origin.as_deref(), Some("watcher:wat_b"));
        assert!(
            messages[0].seq < messages[2].seq,
            "queued watchers run in FIFO order"
        );
        for _ in 0..250 {
            let watcher_a = state.turns.status(&project_key, "watcher:wat_a");
            let watcher_b = state.turns.status(&project_key, "watcher:wat_b");
            if calls.lock().expect("calls").len() >= 6
                && watcher_a.active_turn.is_none()
                && watcher_a.queued.is_empty()
                && watcher_b.active_turn.is_none()
                && watcher_b.queued.is_empty()
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(
            calls.lock().expect("calls").len(),
            6,
            "two auto-continues plus the follow-up watcher verdict wakes"
        );
        let (_, status) = get_json(
            build_router(Arc::clone(&state)),
            &format!("/api/scopes/{scope_id}/assistant/status"),
        )
        .await;
        assert!(status.get("activeTurn").is_none());
        assert!(status["queued"].as_array().expect("queued").is_empty());
        let (countdowns, stops) = state.watcher_presence.snapshot(&scope_id);
        assert!(countdowns.is_empty());
        assert!(
            !stops.values().any(|stop| stop.reason == "dispatch_failed"),
            "queued dispatches must not record dispatch_failed: {stops:?}"
        );
        let main_turns: Vec<_> = store
            .list_turns(&project_key)
            .expect("turns")
            .into_iter()
            .filter(|turn| turn.owner_key == "main" && turn.origin.is_some())
            .collect();
        assert_eq!(main_turns.len(), 2);
        assert!(main_turns
            .iter()
            .all(|turn| turn.status == "completed" && turn.scope_id.is_some()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn queued_watcher_disabled_before_dequeue_stops_without_calling_model() {
        let (assistant, _replies, calls) = ScriptedAssistant::new(Vec::new());
        let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
        let scope_id = state.registry.default_scope();
        let scope = state.registry.scope(&scope_id).expect("scope").clone();
        let project_key = session_scope_key(&scope);
        let store = state.registry.store().expect("store");
        let mut profile = watcher_profile("wat_off", "builtin", "auto_continue", 5);
        profile.countdown_seconds = 300;
        seed_watcher(&state, &scope_id, &profile);

        let busy = state
            .turns
            .start_human(&project_key, "main", None)
            .await
            .expect("hold main conversation");
        let dispatch = tokio::spawn({
            let state = Arc::clone(&state);
            let scope_id = scope_id.clone();
            async move {
                dispatch_watcher_auto_continue(&state, &scope_id, "wat_off", "Keep going").await;
            }
        });
        wait_for_queued_turns(&state, &project_key, "main", 1).await;
        store
            .set_watcher_scope_enabled(&scope_id, "wat_off", false)
            .expect("disable queued watcher");
        busy.finish("completed", None);
        drop(busy);
        dispatch.await.expect("dispatch join");

        assert!(calls.lock().expect("calls").is_empty());
        let (_, stops) = state.watcher_presence.snapshot(&scope_id);
        assert_eq!(stops["wat_off"].reason, "disabled");
        assert!(store
            .get_assistant_session(&project_key)
            .expect("session")
            .is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn human_turn_preempts_active_and_queued_watcher_auto_continues() {
        let (assistant, _replies, calls) =
            ScriptedAssistant::new(vec![Ok("Human answer.".to_owned())]);
        let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
        let app = build_router(Arc::clone(&state));
        let scope_id = state.registry.default_scope();
        let scope = state.registry.scope(&scope_id).expect("scope").clone();
        let project_key = session_scope_key(&scope);
        let store = state.registry.store().expect("store");

        let active = state
            .turns
            .acquire_queued(
                &project_key,
                "main",
                Some("watcher:wat_a"),
                agent::turns::OwnerKind::Watcher,
            )
            .await
            .expect("active watcher lease");
        let queued = tokio::spawn({
            let state = Arc::clone(&state);
            let project_key = project_key.clone();
            async move {
                state
                    .turns
                    .acquire_queued(
                        &project_key,
                        "main",
                        Some("watcher:wat_b"),
                        agent::turns::OwnerKind::Watcher,
                    )
                    .await
            }
        });
        wait_for_queued_turns(&state, &project_key, "main", 1).await;

        let human = tokio::spawn({
            let app = app.clone();
            let scope_id = scope_id.clone();
            async move {
                call(
                    app,
                    assistant_request(
                        &format!("/api/scopes/{scope_id}/assistant"),
                        "target",
                        "Human takes over",
                        Vec::new(),
                    ),
                )
                .await
            }
        });
        for _ in 0..300 {
            if active.cancel_token().is_cancelled() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(
            active.cancel_token().is_cancelled(),
            "human preempts the active watcher turn"
        );
        match queued.await.expect("queued join") {
            Err(agent::turns::TurnCancelReason::Human) => {}
            _ => panic!("queued watcher should be cancelled by the human turn"),
        }
        let (_, stops) = state.watcher_presence.snapshot(&scope_id);
        assert_eq!(stops["wat_a"].reason, "human");
        assert_eq!(stops["wat_b"].reason, "human");
        assert!(
            !human.is_finished(),
            "human waits for the cancelled watcher release"
        );

        active.finish("interrupted", Some("human takeover"));
        drop(active);
        let response = human.await.expect("human join");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            body_json(response).await["turnId"]
                .as_str()
                .map(|id| id.starts_with("trn_")),
            Some(true)
        );
        assert_eq!(calls.lock().expect("calls").len(), 1);

        let main_id = store
            .get_assistant_session(&project_key)
            .expect("session")
            .expect("main session")
            .id;
        let messages = store
            .list_assistant_messages(&main_id, 20)
            .expect("messages");
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].content, "Human takes over");
        assert!(messages.iter().all(|message| message.origin.is_none()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn turn_id_and_status_routes_expose_and_cancel_specific_turns() {
        let (state, _root, dir) = assistant_store_state(Some(Arc::new(MockAssistant {
            prompts: Arc::new(std::sync::Mutex::new(Vec::new())),
        })));
        let app = build_router(Arc::clone(&state));
        let scope_id = state.registry.default_scope();
        let scope = state.registry.scope(&scope_id).expect("scope").clone();
        let project_key = session_scope_key(&scope);
        let store = state.registry.store().expect("store");

        let response = call(
            app.clone(),
            assistant_request(
                &format!("/api/scopes/{scope_id}/assistant"),
                "target",
                "Record my turn",
                Vec::new(),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let answered = body_json(response).await;
        let turn_id = answered["turnId"]
            .as_str()
            .expect("response turn id")
            .to_owned();
        assert!(turn_id.starts_with("trn_"));
        let assistant_seq = answered["assistantSeq"].as_i64().expect("assistant seq");
        let stored = store
            .get_turn(&turn_id)
            .expect("get turn")
            .expect("stored turn");
        assert_eq!(stored.status, "completed");
        let expected_scope = format!("s{assistant_seq}");
        assert_eq!(stored.scope_id.as_deref(), Some(expected_scope.as_str()));
        assert_eq!(
            stored.assistant_session_id,
            answered["sessionId"].as_str().map(str::to_owned)
        );

        let (status, events) = get_json(
            app.clone(),
            &format!("/api/scopes/{scope_id}/assistant/scopes/s{assistant_seq}/events"),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(events["turnId"], turn_id);
        let (status, assistant_status) = get_json(
            app.clone(),
            &format!("/api/scopes/{scope_id}/assistant/status"),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(assistant_status.get("activeTurn").is_none());
        assert!(assistant_status["queued"]
            .as_array()
            .expect("queued")
            .is_empty());

        let active = state
            .turns
            .acquire_queued(
                &project_key,
                "main",
                Some("watcher:wat_a"),
                agent::turns::OwnerKind::Watcher,
            )
            .await
            .expect("active watcher turn");
        let queued = tokio::spawn({
            let state = Arc::clone(&state);
            let project_key = project_key.clone();
            async move {
                state
                    .turns
                    .acquire_queued(
                        &project_key,
                        "main",
                        Some("watcher:wat_b"),
                        agent::turns::OwnerKind::Watcher,
                    )
                    .await
            }
        });
        wait_for_queued_turns(&state, &project_key, "main", 1).await;
        let (_, assistant_status) = get_json(
            app.clone(),
            &format!("/api/scopes/{scope_id}/assistant/status"),
        )
        .await;
        assert_eq!(assistant_status["activeTurn"]["id"], active.id());
        let queued_id = assistant_status["queued"][0]["id"]
            .as_str()
            .expect("queued id")
            .to_owned();
        let response = call(
            app.clone(),
            ai_request(
                "POST",
                &format!("/api/scopes/{scope_id}/turns/{queued_id}/cancel"),
                json!({}),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_json(response).await["cancelled"], true);
        match queued.await.expect("queued join") {
            Err(agent::turns::TurnCancelReason::User) => {}
            _ => panic!("queued target should be cancelled"),
        }
        assert!(!active.cancel_token().is_cancelled());

        let response = call(
            app.clone(),
            ai_request(
                "POST",
                &format!("/api/scopes/{scope_id}/turns/{}/cancel", active.id()),
                json!({}),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_json(response).await["cancelled"], true);
        assert!(active.cancel_token().is_cancelled());
        active.finish("interrupted", None);
        drop(active);

        let response = call(
            app,
            ai_request(
                "POST",
                &format!("/api/scopes/{scope_id}/turns/trn_missing/cancel"),
                json!({}),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn watcher_blocked_engine_and_missing_model_fail_closed() {
        let (assistant, _replies, calls) = ScriptedAssistant::new(Vec::new());
        let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
        let app = build_router(Arc::clone(&state));
        let scope_id = state.registry.default_scope();
        seed_watcher(
            &state,
            &scope_id,
            &watcher_profile("wat_engine", "missing_engine", "nudge", 5),
        );

        let response = call(
            app.clone(),
            ai_request(
                "POST",
                &format!("/api/scopes/{scope_id}/watchers/wat_engine/run"),
                json!({}),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let run = body_json(response).await;
        assert_eq!(run["verdict"], "halt");
        assert!(run["rationale"]
            .as_str()
            .is_some_and(|text| text.contains("not registered")));
        assert!(run["findings"]
            .as_array()
            .expect("findings")
            .iter()
            .any(|finding| finding["key"] == watchers::ENGINE_BLOCKED_KEY));
        assert!(calls.lock().expect("calls").is_empty());

        let (missing_state, _missing_root, missing_dir) = assistant_store_state(None);
        let missing_app = build_router(Arc::clone(&missing_state));
        let missing_scope = missing_state.registry.default_scope();
        seed_watcher(
            &missing_state,
            &missing_scope,
            &watcher_profile("wat_model", "builtin", "nudge", 5),
        );
        let response = call(
            missing_app,
            ai_request(
                "POST",
                &format!("/api/scopes/{missing_scope}/watchers/wat_model/run"),
                json!({}),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let run = body_json(response).await;
        assert_eq!(run["verdict"], "halt");
        assert!(run["rationale"]
            .as_str()
            .is_some_and(|text| text.contains("No Built-in model backend")));
        assert!(run["findings"]
            .as_array()
            .expect("findings")
            .iter()
            .any(|finding| finding["key"] == watchers::MODEL_UNAVAILABLE_KEY));
        let missing_store = missing_state.registry.store().expect("store");
        let row = missing_store
            .get_watcher_scope_state(&missing_scope, "wat_model")
            .expect("state")
            .expect("row");
        assert_eq!(row.last_session_id, None, "no session when no turn ran");

        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&missing_dir);
    }

    #[tokio::test]
    async fn watcher_profile_update_sets_and_clears_model_overrides() {
        let (assistant, _replies, _calls) = ScriptedAssistant::new(Vec::new());
        let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
        let app = build_router(Arc::clone(&state));

        let response = call(
            app.clone(),
            ai_request(
                "POST",
                "/api/watchers",
                json!({
                    "name": "Override watcher",
                    "engineId": "builtin",
                    "model": "model-a",
                    "thinking": "high",
                }),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let created = body_json(response).await;
        let id = created["id"].as_str().expect("watcher id").to_owned();
        assert_eq!(created["model"], "model-a");
        assert_eq!(created["thinking"], "high");

        // Updating one override leaves the other alone.
        let response = call(
            app.clone(),
            ai_request(
                "PUT",
                &format!("/api/watchers/{id}"),
                json!({ "model": "model-b" }),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let (_, listed) = get_json(app.clone(), "/api/watchers").await;
        let row = &listed["watchers"][0];
        assert_eq!(row["model"], "model-b");
        assert_eq!(row["thinking"], "high");

        // Present-but-empty values clear the saved overrides back to inherited.
        let response = call(
            app.clone(),
            ai_request(
                "PUT",
                &format!("/api/watchers/{id}"),
                json!({ "model": "", "thinking": "  " }),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let (_, listed) = get_json(app, "/api/watchers").await;
        let row = &listed["watchers"][0];
        assert!(row["model"].is_null());
        assert!(row["thinking"].is_null());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn watcher_malformed_or_failed_turn_halts_and_reset_clears_sessions() {
        let (assistant, _replies, _calls) = ScriptedAssistant::new(vec![
            Ok("Everything looks fine, keep going!".to_owned()),
            Err("provider is down".to_owned()),
        ]);
        let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
        let app = build_router(Arc::clone(&state));
        let scope_id = state.registry.default_scope();
        let store = state.registry.store().expect("store");
        seed_watcher(
            &state,
            &scope_id,
            &watcher_profile("wat_mal", "builtin", "nudge", 5),
        );
        seed_watcher(
            &state,
            &scope_id,
            &watcher_profile("wat_fail", "builtin", "nudge", 5),
        );

        let response = call(
            app.clone(),
            ai_request(
                "POST",
                &format!("/api/scopes/{scope_id}/watchers/wat_mal/run"),
                json!({}),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let malformed = body_json(response).await;
        assert_eq!(malformed["verdict"], "halt");
        assert!(malformed["findings"]
            .as_array()
            .expect("findings")
            .iter()
            .any(|finding| finding["key"] == watchers::MALFORMED_VERDICT_KEY));
        let malformed_agent = malformed["sessionId"]
            .as_str()
            .expect("malformed run still records its session")
            .to_owned();

        let response = call(
            app.clone(),
            ai_request(
                "POST",
                &format!("/api/scopes/{scope_id}/watchers/wat_fail/run"),
                json!({}),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let failed = body_json(response).await;
        assert_eq!(failed["verdict"], "halt");
        assert!(failed["findings"]
            .as_array()
            .expect("findings")
            .iter()
            .any(|finding| finding["key"] == watchers::TURN_FAILED_KEY));
        let failed_agent = failed["sessionId"]
            .as_str()
            .expect("failed run records its agent session")
            .to_owned();

        let scope = state.registry.scope(&scope_id).expect("scope");
        let session_key = session_scope_key(&scope);
        assert!(store
            .get_agent_session(&scope_id, &malformed_agent)
            .expect("read")
            .is_some());
        assert!(store
            .get_assistant_session_for_owner(&session_key, "watcher:wat_mal")
            .expect("read")
            .is_some());

        let response = call(
            app.clone(),
            ai_request(
                "POST",
                &format!("/api/scopes/{scope_id}/watchers/wat_mal/reset"),
                json!({}),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_json(response).await["ok"], true);
        assert!(store
            .get_agent_session(&scope_id, &malformed_agent)
            .expect("read")
            .is_none());
        assert!(store
            .get_assistant_session_for_owner(&session_key, "watcher:wat_mal")
            .expect("read")
            .is_none());
        assert!(
            store
                .get_agent_session(&scope_id, &failed_agent)
                .expect("read")
                .is_some(),
            "resetting one watcher must not delete another watcher's session"
        );
        let row = store
            .get_watcher_scope_state(&scope_id, "wat_mal")
            .expect("state")
            .expect("row");
        assert_eq!(row.last_session_id, None);
        assert_eq!(row.consecutive_turns, 0);
        let malformed_findings = store
            .list_open_findings(&scope_id, Some("wat_mal"))
            .expect("findings");
        assert!(malformed_findings
            .iter()
            .any(|finding| finding.finding_key == watchers::MALFORMED_VERDICT_KEY));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn watcher_wake_denies_mutating_tools_even_when_named_in_the_allowlist() {
        let concrete = Arc::new(ToolAttemptAssistant {
            step: std::sync::atomic::AtomicUsize::new(0),
            advertised: std::sync::Mutex::new(Vec::new()),
        });
        let backend: Arc<dyn assistant::AssistantBackend> = concrete.clone();
        let (state, root, dir) = assistant_store_state(Some(backend));
        let app = build_router(Arc::clone(&state));
        let scope_id = state.registry.default_scope();
        let store = state.registry.store().expect("store");
        let mut profile = watcher_profile("wat_ro", "builtin", "nudge", 5);
        profile.allowed_tools_json =
            json!(["workspace.write_file", "workspace.read_file"]).to_string();
        seed_watcher(&state, &scope_id, &profile);

        let response = call(
            app,
            ai_request(
                "POST",
                &format!("/api/scopes/{scope_id}/watchers/wat_ro/run"),
                json!({}),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let run = body_json(response).await;
        assert_eq!(run["ok"], true);
        assert_eq!(
            run["verdict"], "complete",
            "the backend reached its final verdict after the denied tool attempt: {run}"
        );
        assert!(
            !std::path::Path::new(&root)
                .join("watcher-should-not-write.txt")
                .exists(),
            "read-only watcher must never write a file"
        );
        let advertised = concrete.advertised.lock().expect("advertised").clone();
        assert!(
            advertised.len() >= 2,
            "the backend was called before and after the denied tool: {advertised:?}"
        );
        let _ = store;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn watcher_session_chat_is_read_only_unstamped_and_events_resolve_owner() {
        let (assistant, _replies, calls) = ScriptedAssistant::new(vec![
            Ok("Read-only chat reply.".to_owned()),
            Err("provider is down".to_owned()),
            Ok(
                "{\"verdict\":\"continue\",\"rationale\":\"Still working\",\"findings\":[]}"
                    .to_owned(),
            ),
        ]);
        let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
        let app = build_router(Arc::clone(&state));
        let scope_id = state.registry.default_scope();
        let store = state.registry.store().expect("store");
        let profile = watcher_profile("wat_chat", "builtin", "nudge", 5);
        seed_watcher(&state, &scope_id, &profile);
        let scope = state.registry.scope(&scope_id).expect("scope").clone();
        let session_key = session_scope_key(&scope);

        let (status, empty) = get_json(
            app.clone(),
            &format!("/api/scopes/{scope_id}/watchers/wat_chat/session"),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(empty["watcherId"], "wat_chat");
        assert!(empty["session"].is_null());
        assert_eq!(empty["messages"].as_array().expect("messages").len(), 0);
        assert!(empty["agentSession"].is_null());

        let response = call(
            app.clone(),
            ai_request(
                "POST",
                &format!("/api/scopes/{scope_id}/watchers/wat_chat/chat"),
                json!({ "message": "  What is left?  " }),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let chat = body_json(response).await;
        assert_eq!(chat["ok"], true);
        assert_eq!(chat["watcherId"], "wat_chat");
        let messages = chat["messages"].as_array().expect("messages");
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0]["role"], "user");
        assert_eq!(messages[0]["content"], "What is left?");
        assert!(
            messages[0].get("origin").is_none(),
            "direct human chat is unstamped"
        );
        assert_eq!(messages[1]["role"], "assistant");
        assert_eq!(messages[1]["content"], "Read-only chat reply.");
        assert!(
            messages[1].get("origin").is_none(),
            "direct chat replies stay unstamped"
        );
        assert_eq!(chat["agentSession"]["status"], "completed");
        let chat_agent_id = chat["agentSession"]["id"]
            .as_str()
            .expect("agent session id")
            .to_owned();
        let chat_assistant_id = chat["session"]["id"]
            .as_str()
            .expect("assistant session id")
            .to_owned();

        let recorded = calls.lock().expect("calls").clone();
        assert_eq!(recorded.len(), 1);
        assert!(
            recorded[0].0.contains("Watcher chat role"),
            "direct chat uses the read-only chat system prompt: {}",
            recorded[0].0
        );
        assert!(
            !recorded[0].0.contains("Verdict response contract"),
            "direct chat must not request a JSON verdict"
        );
        assert!(
            recorded[0].1.contains("What is left?"),
            "direct chat question reaches the model: {}",
            recorded[0].1
        );

        let watcher_session = store
            .get_assistant_session_for_owner(&session_key, "watcher:wat_chat")
            .expect("read")
            .expect("watcher session");
        assert_eq!(watcher_session.id, chat_assistant_id);
        let state_row = store
            .get_watcher_scope_state(&scope_id, "wat_chat")
            .expect("state")
            .expect("row");
        assert_eq!(
            state_row.consecutive_turns, 0,
            "direct chat does not count as a watcher turn"
        );
        assert_eq!(state_row.last_session_id, None);
        assert!(store
            .list_open_findings(&scope_id, Some("wat_chat"))
            .expect("findings")
            .is_empty());

        // The events route must read the owner's conversation, not the main session.
        store
            .append_agent_event(
                &chat_assistant_id,
                "s2",
                "Observation",
                None,
                r#"{"note":"watcher-only"}"#,
            )
            .expect("append watcher event");
        let (status, events) = get_json(
            app.clone(),
            &format!("/api/scopes/{scope_id}/sessions/{chat_agent_id}/events"),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(events["scope"]["sessionId"], chat_assistant_id);
        assert!(events["events"]
            .as_array()
            .expect("events")
            .iter()
            .any(|event| event["payload"]["note"] == "watcher-only"));

        // A failed chat turn interrupts its placeholder, marks the mapped row failed and
        // still leaves watcher findings/state untouched.
        let response = call(
            app.clone(),
            ai_request(
                "POST",
                &format!("/api/scopes/{scope_id}/watchers/wat_chat/chat"),
                json!({ "message": "Fail please" }),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let (status, failed) = get_json(
            app.clone(),
            &format!("/api/scopes/{scope_id}/watchers/wat_chat/session"),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let messages = failed["messages"].as_array().expect("messages");
        assert_eq!(messages.len(), 4);
        assert_eq!(messages[2]["content"], "Fail please");
        assert!(messages[2].get("origin").is_none());
        assert_eq!(messages[3]["status"], "interrupted");
        assert!(!messages[3]["content"]
            .as_str()
            .unwrap_or("")
            .trim()
            .is_empty());
        assert!(messages[3].get("origin").is_none());
        assert_eq!(failed["agentSession"]["status"], "failed");
        assert!(store
            .list_open_findings(&scope_id, Some("wat_chat"))
            .expect("findings")
            .is_empty());
        assert_eq!(
            store
                .get_watcher_scope_state(&scope_id, "wat_chat")
                .expect("state")
                .expect("row")
                .consecutive_turns,
            0
        );

        // The default projection follows the newest turn while an explicit scope id
        // still exposes the earlier archived turn from the same owner session.
        let (status, newest) = get_json(
            app.clone(),
            &format!("/api/scopes/{scope_id}/sessions/{chat_agent_id}/events"),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(newest["scopeId"], "s4");
        let (status, older_scope) = get_json(
            app.clone(),
            &format!("/api/scopes/{scope_id}/sessions/{chat_agent_id}/events?scopeId=s2"),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(older_scope["scopeId"], "s2");
        assert!(older_scope["events"]
            .as_array()
            .expect("events")
            .iter()
            .any(|event| event["payload"]["note"] == "watcher-only"));
        let (status, invalid_scope) = get_json(
            app.clone(),
            &format!("/api/scopes/{scope_id}/sessions/{chat_agent_id}/events?scopeId=bad"),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(invalid_scope["error"].is_string());

        // Automatic watcher wakes keep the owner origin and share the same transcript.
        let response = call(
            app.clone(),
            ai_request(
                "POST",
                &format!("/api/scopes/{scope_id}/watchers/wat_chat/run"),
                json!({}),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let run = body_json(response).await;
        assert_eq!(run["verdict"], "continue");
        let (status, after_run) = get_json(
            app.clone(),
            &format!("/api/scopes/{scope_id}/watchers/wat_chat/session"),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let messages = after_run["messages"].as_array().expect("messages");
        assert_eq!(messages.len(), 6);
        assert_eq!(messages[4]["origin"], "watcher:wat_chat");
        assert_eq!(messages[5]["origin"], "watcher:wat_chat");
        assert_eq!(after_run["agentSession"]["status"], "completed");
        let (status, latest_after_run) = get_json(
            app.clone(),
            &format!("/api/scopes/{scope_id}/sessions/{chat_agent_id}/events"),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(latest_after_run["scopeId"], "s6");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn queued_human_inputs_wait_for_active_turn_then_run_fifo_and_hydrate_pending() {
        let (assistant, _replies, calls) = ScriptedAssistant::new(vec![
            Ok("Queued one done.".to_owned()),
            Ok("Queued two done.".to_owned()),
        ]);
        let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
        let app = build_router(Arc::clone(&state));
        let scope_id = state.registry.default_scope();
        let scope = state.registry.scope(&scope_id).expect("scope").clone();
        let project_key = session_scope_key(&scope);
        let store = state.registry.store().expect("store");
        let busy = state
            .turns
            .start_human(&project_key, "main", None)
            .await
            .expect("hold main conversation");

        let mut ids = Vec::new();
        for text in ["Queued one", "Queued two"] {
            let response = call(
                app.clone(),
                assistant_loop_request(
                    &format!("/api/scopes/{scope_id}/assistant/inbox"),
                    text,
                    Some("queue"),
                ),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK);
            let body = body_json(response).await;
            assert_eq!(body["ok"], true);
            ids.push(
                body["pending"]["id"]
                    .as_str()
                    .expect("pending id")
                    .to_owned(),
            );
        }
        let (status, snapshot) = get_json(
            app.clone(),
            &format!("/api/scopes/{scope_id}/assistant/session"),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let pending = snapshot["pending"].as_array().expect("pending array");
        assert_eq!(pending.len(), 2);
        assert_eq!(pending[0]["text"], "Queued one");
        assert_eq!(pending[1]["text"], "Queued two");
        assert_eq!(pending[0]["delivery"], "queue");
        assert_ne!(ids[0], ids[1]);

        tokio::time::sleep(Duration::from_millis(80)).await;
        assert!(
            calls.lock().expect("calls").is_empty(),
            "queued inputs must not start while the active turn holds the lease"
        );

        busy.finish("completed", None);
        drop(busy);
        let session = store
            .get_or_create_assistant_session(&project_key)
            .expect("session");
        let mut messages = Vec::new();
        for _ in 0..300 {
            messages = store
                .list_assistant_messages(&session.id, 20)
                .expect("messages");
            if messages.len() == 4
                && messages
                    .iter()
                    .filter(|message| message.role == "assistant" && message.status == "complete")
                    .count()
                    == 2
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(messages.len(), 4, "both queued prompts archive turns");
        assert_eq!(messages[0].content, "Queued one");
        assert_eq!(messages[1].content, "Queued one done.");
        assert_eq!(messages[2].content, "Queued two");
        assert_eq!(messages[3].content, "Queued two done.");
        assert_eq!(calls.lock().expect("calls").len(), 2);
        let (_, after) = get_json(
            app.clone(),
            &format!("/api/scopes/{scope_id}/assistant/session"),
        )
        .await;
        assert!(
            after.get("pending").is_none()
                || after["pending"]
                    .as_array()
                    .is_some_and(|items| items.is_empty())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn pending_inbox_can_be_cancelled_without_calling_the_model() {
        let (assistant, _replies, calls) = ScriptedAssistant::new(Vec::new());
        let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
        let app = build_router(Arc::clone(&state));
        let scope_id = state.registry.default_scope();
        let scope = state.registry.scope(&scope_id).expect("scope").clone();
        let project_key = session_scope_key(&scope);
        let busy = state
            .turns
            .start_human(&project_key, "main", None)
            .await
            .expect("hold main conversation");
        let response = call(
            app.clone(),
            assistant_loop_request(
                &format!("/api/scopes/{scope_id}/assistant/inbox"),
                "Cancel this prompt",
                Some("queue"),
            ),
        )
        .await;
        let body = body_json(response).await;
        let item_id = body["pending"]["id"].as_str().expect("pending id");
        let response = call(
            app.clone(),
            ai_request(
                "POST",
                &format!("/api/scopes/{scope_id}/assistant/inbox/{item_id}/cancel"),
                json!({}),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_json(response).await["cancelled"], true);
        busy.finish("completed", None);
        drop(busy);
        tokio::time::sleep(Duration::from_millis(120)).await;
        assert!(calls.lock().expect("calls").is_empty());
        let (_, snapshot) = get_json(
            app.clone(),
            &format!("/api/scopes/{scope_id}/assistant/session"),
        )
        .await;
        assert!(
            snapshot.get("pending").is_none()
                || snapshot["pending"]
                    .as_array()
                    .is_some_and(|items| items.is_empty())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn steering_pending_input_cancels_active_human_turn_and_runs_next_with_partial_output() {
        let entered = Arc::new((std::sync::Mutex::new(false), std::sync::Condvar::new()));
        let release = Arc::new((std::sync::Mutex::new(false), std::sync::Condvar::new()));
        let calls = Arc::new(std::sync::Mutex::new(0usize));
        let backend = Arc::new(GatedAssistant {
            calls: Arc::clone(&calls),
            entered: Arc::clone(&entered),
            release: Arc::clone(&release),
        });
        let (state, _root, dir) = assistant_store_state(Some(backend));
        let app = build_router(Arc::clone(&state));
        let scope_id = state.registry.default_scope();
        let scope = state.registry.scope(&scope_id).expect("scope").clone();
        let project_key = session_scope_key(&scope);
        let store = state.registry.store().expect("store");

        let first_app = app.clone();
        let first_scope = scope_id.clone();
        let first = tokio::spawn(async move {
            call(
                first_app,
                assistant_loop_request(
                    &format!("/api/scopes/{first_scope}/assistant"),
                    "Initial long work",
                    None,
                ),
            )
            .await
        });
        for _ in 0..200 {
            let started = *entered.0.lock().expect("entered flag");
            if started
                && state
                    .turns
                    .status(&project_key, "main")
                    .active_turn
                    .is_some()
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(
            *entered.0.lock().expect("entered flag"),
            "first turn blocked in model"
        );

        let response = call(
            app.clone(),
            assistant_loop_request(
                &format!("/api/scopes/{scope_id}/assistant/inbox"),
                "Change direction now",
                Some("steer"),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        tokio::time::sleep(Duration::from_millis(120)).await;
        {
            let (flag, ready) = &*release;
            *flag.lock().expect("release flag") = true;
            ready.notify_all();
        }
        let _ = tokio::time::timeout(Duration::from_secs(5), first)
            .await
            .expect("first turn finishes")
            .expect("first join");
        let session = store
            .get_or_create_assistant_session(&project_key)
            .expect("session");
        let mut messages = Vec::new();
        for _ in 0..300 {
            messages = store
                .list_assistant_messages(&session.id, 20)
                .expect("messages");
            if messages.len() == 4
                && messages[1].status == "interrupted"
                && messages[3].status == "complete"
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(messages.len(), 4, "steer delivered as the next turn");
        assert_eq!(messages[0].content, "Initial long work");
        assert_eq!(messages[1].status, "interrupted");
        assert_eq!(messages[1].content, "Initial partial output.");
        assert_eq!(messages[2].content, "Change direction now");
        assert_eq!(messages[3].status, "complete");
        assert_eq!(messages[3].content, "Steered answer.");
        assert_eq!(*calls.lock().expect("calls"), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn pending_inbox_resumes_on_router_build() {
        let (assistant, _replies, calls) =
            ScriptedAssistant::new(vec![Ok("Resumed answer.".to_owned())]);
        let (state, _root, dir) = assistant_store_state(Some(Arc::new(assistant)));
        let scope_id = state.registry.default_scope();
        let scope = state.registry.scope(&scope_id).expect("scope").clone();
        let project_key = session_scope_key(&scope);
        let store = state.registry.store().expect("store");
        let session = store
            .get_or_create_assistant_session(&project_key)
            .expect("session");
        let request = assistant::AssistantRequest {
            fn_id: "target".to_owned(),
            question: "Resume me".to_owned(),
            include: Vec::new(),
            agent_loop: true,
            mode: "build".to_owned(),
            access: "full".to_owned(),
            ..Default::default()
        };
        store
            .admit_session_inbox(
                &session.id,
                &project_key,
                "main",
                "queue",
                "Resume me",
                &serde_json::to_string(&request).expect("request json"),
            )
            .expect("seed pending");
        let _app = build_router(Arc::clone(&state));
        let mut messages = Vec::new();
        for _ in 0..300 {
            messages = store
                .list_assistant_messages(&session.id, 20)
                .expect("messages");
            if messages.len() == 2 && messages[1].status == "complete" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].content, "Resume me");
        assert_eq!(messages[1].content, "Resumed answer.");
        assert_eq!(calls.lock().expect("calls").len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
