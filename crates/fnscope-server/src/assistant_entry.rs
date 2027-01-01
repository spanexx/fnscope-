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

/// Compatibility route: asks the assistant about a function in the default scope.
pub(crate) async fn assistant_compat(
    State(state): State<Arc<AppState>>,
    Json(request): Json<assistant::AssistantRequest>,
) -> Response {
    let default_scope = state.registry.default_scope();
    answer_via_task(&state, &default_scope, request).await
}

/// Additive route: answers only inside one whitelisted scope.
pub(crate) async fn scoped_assistant(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(request): Json<assistant::AssistantRequest>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    answer_via_task(&state, &id, request).await
}

/// Rejects an image attachment before archiving when the active engine cannot accept it.
fn image_engine_error(state: &AppState, image: Option<&str>) -> Option<Response> {
    image?;
    let active = state.engines.active_id();
    let list = state.engines.list();
    let supported = list
        .engines
        .iter()
        .find(|engine| engine.id == active)
        .is_some_and(|engine| engine.capabilities.images);
    if supported {
        return None;
    }
    Some(assistant_error(
        StatusCode::BAD_REQUEST,
        format!("agent engine `{active}` does not support image attachments"),
    ))
}

/// Runs one assistant turn on its own task so client aborts cannot drop the
/// turn lease while blocking archive/model work is still running.
pub(crate) async fn answer_via_task(
    state: &Arc<AppState>,
    scope_id: &str,
    request: assistant::AssistantRequest,
) -> Response {
    if let Some(response) = image_engine_error(state, request.image.as_deref()) {
        return response;
    }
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

/// Re-runs an interrupted turn with its existing archived seqs and lease.
pub(crate) async fn answer_resume_via_task(
    state: &Arc<AppState>,
    scope_id: &str,
    request: assistant::AssistantRequest,
    target: ResumeTarget,
    lease: agent::turns::TurnLease,
) -> Response {
    if let Some(response) = image_engine_error(state, request.image.as_deref()) {
        lease.finish(
            "cancelled",
            Some("image attachments are not supported by this engine"),
        );
        return response;
    }
    let state = Arc::clone(state);
    let scope_id = scope_id.to_owned();
    match tokio::spawn(async move {
        answer_in_scope_with_turn(&state, &scope_id, request, Some(lease), Some(target)).await
    })
    .await
    {
        Ok(response) => response,
        Err(error) => assistant_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("assistant resume task failed: {error}"),
        ),
    }
}

/// Body of `POST /api/scopes/{id}/assistant/activity`.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AssistantActivityBody {
    /// typing | focus | send | edit; omitted or unknown reads as typing.
    #[serde(default)]
    pub(crate) kind: Option<String>,
}

/// POST /api/scopes/{id}/assistant/activity - human presence ping that pauses countdowns.
pub(crate) async fn scoped_assistant_activity(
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
pub(crate) async fn answer_in_scope(
    state: &Arc<AppState>,
    scope_id: &str,
    request: assistant::AssistantRequest,
) -> Response {
    answer_in_scope_with_turn(state, scope_id, request, None, None).await
}
