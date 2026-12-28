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
mod routes;
mod runner;
mod session;
mod symbols;
mod terminal;
mod types;
mod voice;
mod watcher;
mod watchers;
mod workspace;
#[allow(unused_imports)]
pub(crate) use routes::*;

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
mod tests;
