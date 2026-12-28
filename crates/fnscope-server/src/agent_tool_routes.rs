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

/// Compatibility route: serves the workspace's default scope graph.
pub(crate) async fn fn_graph(State(state): State<Arc<AppState>>) -> Response {
    let default_scope = state.registry.default_scope();
    graph_for_scope(&state, &default_scope).await
}

/// Request body for one native tool call through the MCP bridge.
#[derive(Deserialize)]
pub(crate) struct AgentToolCallRequest {
    /// Native tool name, e.g. `workspace.write_file`.
    pub(crate) name: String,
    /// Validated by the tool's own advertised schema at dispatch time.
    #[serde(default)]
    pub(crate) arguments: Value,
    /// Turn mode the caller runs under; `plan` rejects mutating calls.
    #[serde(default)]
    pub(crate) mode: Option<String>,
    /// Access level the caller runs under (`full` or `limited`).
    #[serde(default)]
    pub(crate) access: Option<String>,
}

/// Optional watcher id carried by the MCP routes' query string.
#[derive(Default, Deserialize)]
pub(crate) struct AgentMcpQuery {
    /// Watcher profile whose read-only policy bounds this tool surface.
    #[serde(default)]
    pub(crate) watcher: Option<String>,
}

/// Builds the native-tool bridge context for one registered project scope.
///
/// When `watcher` is present the context is forced to that watcher's plan-mode,
/// read-only, allowlisted policy regardless of the caller's own headers or body.
pub(crate) fn mcp_context(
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
pub(crate) async fn scoped_agent_tools(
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
pub(crate) async fn scoped_agent_tool_call(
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
pub(crate) async fn scoped_agent_mcp(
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
pub(crate) async fn scoped_agent_mcp_no_stream() -> Response {
    StatusCode::METHOD_NOT_ALLOWED.into_response()
}

/// Additive route: serves one whitelisted scope's validated graph.
pub(crate) async fn scoped_fn_graph(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    graph_for_scope(&state, &id).await
}

/// Loads and serializes a graph, validating it before any text reaches the UI (D-8).
pub(crate) async fn graph_for_scope(state: &AppState, scope_id: &str) -> Response {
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
pub(crate) fn error_response(status: StatusCode, message: String) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

/// 404 for a scope id that is not in the registry; the id is never resolved as a path.
pub(crate) fn unknown_scope(id: &str) -> Response {
    error_response(StatusCode::NOT_FOUND, format!("unknown scope: {id}"))
}
