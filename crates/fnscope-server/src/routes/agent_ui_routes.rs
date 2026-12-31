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

/// Body of a permission decision.
#[derive(Deserialize)]
pub(crate) struct AgentPermissionReply {
    pub(crate) reply: String,
    #[serde(default)]
    pub(crate) feedback: Option<String>,
}

/// POST /api/scopes/{id}/assistant/scopes/{scope_id}/permissions/{call_id}.
pub(crate) async fn scoped_agent_permission_reply(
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
pub(crate) struct UiAckRequest {
    /// False when the browser handler failed.
    #[serde(default)]
    pub(crate) ok: Option<bool>,
    /// Refreshed screen snapshot; missing is still an acknowledgement.
    #[serde(default)]
    pub(crate) snapshot: Option<serde_json::Value>,
    /// Optional captured JPEG/PNG/WebP image.
    #[serde(default)]
    pub(crate) image: Option<agent::ui_bridge::UiImage>,
    /// Optional structured payload such as terminal output.
    #[serde(default)]
    pub(crate) data: Option<serde_json::Value>,
    /// Optional failure reason.
    #[serde(default)]
    pub(crate) error: Option<String>,
}

/// Validates one image acknowledgement before it can reach the model.
pub(crate) fn validate_ack_image(image: &agent::ui_bridge::UiImage) -> Result<(), String> {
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
pub(crate) fn fnscope_server_asset_image_limit() -> usize {
    crate::assistant::MAX_IMAGE_CHARS
}

/// POST /api/scopes/{id}/assistant/ui-ack/{command_id}.
pub(crate) async fn scoped_ui_ack(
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
pub(crate) struct AssistantSessionSettingsRequest {
    /// 16000, 50000 or 200000.
    #[serde(default)]
    pub(crate) token_ceiling: i64,
    /// deterministic or llm.
    #[serde(default)]
    pub(crate) compaction_mode: String,
}

/// POST /api/assistant/session/settings — update one scope's session budget.
pub(crate) async fn assistant_session_settings(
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
pub(crate) async fn scoped_assistant_session_settings(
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
pub(crate) async fn session_settings_response(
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
pub(crate) const MAX_SESSION_MESSAGES: usize = 10_000;

/// Returns an assistant-shaped error body so the panel can render one shape.
pub(crate) fn assistant_error(status: StatusCode, message: String) -> Response {
    (
        status,
        Json(assistant::AssistantResponse {
            ok: false,
            turn_id: None,
            answer: None,
            error: Some(message),
            reason: None,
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
pub(crate) fn assistant_error_archived(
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
            reason: None,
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
