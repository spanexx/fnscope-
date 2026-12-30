use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use super::file_paths::scope_scan_root;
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

/// Terminal routes spawn shells, so they exist only for a loopback listener,
/// unless a local development server explicitly opts in with
/// `FNSCOPE_ALLOW_REMOTE_TERMINAL=1` (for a WSL server reached through its IP).
pub(crate) fn terminal_loopback_only(state: &AppState) -> Result<(), Response> {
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
pub(crate) struct TerminalInput {
    pub(crate) input: String,
}

/// Body of `POST /api/terminal/sessions/{id}/resize`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TerminalResize {
    pub(crate) rows: u16,
    pub(crate) cols: u16,
}

/// Query of `GET /api/terminal/sessions/{id}/output`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TerminalReadQuery {
    #[serde(default)]
    pub(crate) lines: Option<usize>,
}

/// Query of `GET /api/terminal/scope-cwd`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TerminalScopeQuery {
    pub(crate) scope_id: Option<String>,
}

/// Canonical root of one registered scope, used as the terminal working directory.
pub(crate) fn resolve_scope_cwd(state: &AppState, scope_id: &str) -> Result<String, String> {
    let scope = state
        .registry
        .scope(scope_id)
        .ok_or_else(|| format!("unknown scope: {scope_id}"))?;
    let root = scope_scan_root(&scope);
    if root.as_os_str().is_empty() {
        return Err(format!("scope has no workspace root: {scope_id}"));
    }
    Ok(
        fnscope_store::canonical_root(&root)
            .unwrap_or_else(|_| root.to_string_lossy().into_owned()),
    )
}

/// Resolves the active scope's canonical root for the terminal UI.
pub(crate) async fn terminal_scope_cwd(
    State(state): State<Arc<AppState>>,
    Query(query): Query<TerminalScopeQuery>,
) -> Response {
    if let Err(response) = terminal_loopback_only(&state) {
        return response;
    }
    let scope_id = query.scope_id.as_deref().unwrap_or_default().trim();
    if scope_id.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "scopeId is required".to_owned());
    }
    match resolve_scope_cwd(&state, scope_id) {
        Ok(cwd) => Json(json!({ "scopeId": scope_id, "cwd": cwd })).into_response(),
        Err(message) => error_response(StatusCode::BAD_REQUEST, message),
    }
}

/// Lists every live PTY session.
pub(crate) async fn terminal_sessions_list(State(state): State<Arc<AppState>>) -> Response {
    if let Err(response) = terminal_loopback_only(&state) {
        return response;
    }
    Json(json!({ "sessions": state.terminal.list() })).into_response()
}

/// Spawns one user shell or agent command session in the active scope root.
pub(crate) async fn terminal_sessions_create(
    State(state): State<Arc<AppState>>,
    Json(mut request): Json<terminal::session::CreateRequest>,
) -> Response {
    if let Err(response) = terminal_loopback_only(&state) {
        return response;
    }
    let scope_id = request
        .scope_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    request.scope_id = scope_id.clone();
    if let Some(scope_id) = scope_id.as_deref() {
        match resolve_scope_cwd(&state, scope_id) {
            Ok(root) => {
                // Explicit cwd keeps override precedence over the scope root.
                if request.cwd.is_none() {
                    request.cwd = Some(root);
                }
            }
            Err(message) => return error_response(StatusCode::BAD_REQUEST, message),
        }
    }
    match state.terminal.create(request) {
        Ok(view) => Json(view).into_response(),
        Err(message) => error_response(StatusCode::BAD_REQUEST, message),
    }
}

/// Writes raw input, including Ctrl+C.
pub(crate) async fn terminal_session_input(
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
pub(crate) async fn terminal_session_resize(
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
pub(crate) async fn terminal_session_output(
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
pub(crate) async fn terminal_session_delete(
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
pub(crate) fn terminal_sse_payload(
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
pub(crate) async fn terminal_session_stream(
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
