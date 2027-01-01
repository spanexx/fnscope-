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

/// POST /api/scopes/{id}/watchers/{watcher_id}/countdown - human control.
pub(crate) async fn scoped_watcher_countdown(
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
                if let Some(store) = state.registry.store() {
                    let _ = store.finish_watcher_claims_for_source(
                        &scope.id,
                        &watcher_id,
                        "cancelled",
                        "countdown cancelled by the human",
                    );
                }
                Json(json!({ "ok": true })).into_response()
            } else {
                error_response(
                    StatusCode::NOT_FOUND,
                    format!("no active countdown for watcher: {watcher_id}"),
                )
            }
        }
        "take_over" => match state.watcher_presence.take_over(&scope.id, &watcher_id) {
            Some(prompt) => {
                if let Some(store) = state.registry.store() {
                    let _ = store.finish_watcher_claims_for_source(
                        &scope.id,
                        &watcher_id,
                        "cancelled",
                        "prompt taken over by the human",
                    );
                }
                Json(json!({ "ok": true, "prompt": prompt })).into_response()
            }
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
pub(crate) struct WatcherChatBody {
    /// Direct human message; normalized like an assistant question.
    #[serde(default)]
    message: String,
}

/// GET /api/scopes/{id}/watchers/{watcher_id}/session - transcript and mapped session.
pub(crate) async fn scoped_watcher_session(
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
pub(crate) async fn scoped_watcher_chat(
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
    if let Some(store) = state.registry.store() {
        let _ = store.finish_active_watcher_claims(
            &scope.id,
            "superseded",
            "human took over with watcher chat",
        );
    }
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
