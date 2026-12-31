//! HTTP seam for the session inbox: admit, list, steer, re-queue and cancel pending inputs.

use std::sync::Arc;

use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use super::runtime::spawn_pump;
use super::session_scope_key;
use super::snapshot::pending_views;
use crate::agent::stream;
use crate::assistant::{self, AssistantRequest};
use crate::{AppState, ScopeConfig};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct InboxAdmissionBody {
    #[serde(flatten)]
    request: AssistantRequest,
    #[serde(default)]
    delivery: Option<String>,
}

fn resolve_scope(state: &AppState, id: &str) -> Result<ScopeConfig, Response> {
    if !crate::is_valid_scope_id(id) {
        return Err(crate::unknown_scope(id));
    }
    state
        .registry
        .scope(id)
        .ok_or_else(|| crate::unknown_scope(id))
}

fn normalize_request(mut request: AssistantRequest) -> Result<AssistantRequest, String> {
    if crate::assistant_compaction::is_compact_command(request.command.as_deref()) {
        request.question = match assistant::normalize_question(&request.question) {
            Ok(question) => question,
            Err(_) if request.question.trim().is_empty() => "Compact the conversation".to_owned(),
            Err(message) => return Err(message),
        };
    } else {
        request.question = assistant::normalize_question(&request.question)?;
    }
    request.mode = match request.mode.trim() {
        "" | "build" => "build".to_owned(),
        "plan" => "plan".to_owned(),
        other => return Err(format!("unknown agent mode: {other}")),
    };
    request.access = match request.access.trim() {
        "" | "full" => "full".to_owned(),
        "limited" => "limited".to_owned(),
        other => return Err(format!("unknown access level: {other}")),
    };
    Ok(request)
}

async fn session_for_scope(
    state: &AppState,
    scope: &ScopeConfig,
) -> Result<
    (
        std::sync::Arc<fnscope_store::Store>,
        fnscope_store::AssistantSession,
    ),
    Response,
> {
    let Some(store) = state.registry.store() else {
        return Err(crate::unknown_scope(&scope.id));
    };
    let (token_ceiling, compaction_mode) = {
        let ai = state
            .ai
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        (
            ai.settings.token_ceiling,
            ai.settings.compaction_mode.clone(),
        )
    };
    let key = session_scope_key(scope);
    let store_for_task = Arc::clone(&store);
    let session = tokio::task::spawn_blocking(move || {
        store_for_task.get_or_create_assistant_session_with_defaults(
            &key,
            token_ceiling,
            &compaction_mode,
        )
    })
    .await;
    match session {
        Ok(Ok(session)) => Ok((store, session)),
        Ok(Err(error)) => Err(crate::assistant_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not resolve the assistant session: {error}"),
        )),
        Err(error) => Err(crate::assistant_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("assistant session task failed: {error}"),
        )),
    }
}

fn publish_changed(store: &fnscope_store::Store, session_id: &str) {
    let pending = store
        .list_session_inbox(session_id)
        .map(|items| items.len())
        .unwrap_or(0);
    stream::publish_inbox_changed(session_id, pending);
}

/// POST /api/scopes/{id}/assistant/inbox - admit one pending human prompt.
pub(crate) async fn scoped_assistant_inbox(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<InboxAdmissionBody>,
) -> Response {
    let scope = match resolve_scope(&state, &id) {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let delivery = body
        .delivery
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("queue");
    if !matches!(delivery, "queue" | "steer") {
        return crate::assistant_error(
            StatusCode::BAD_REQUEST,
            format!("unknown delivery mode: {delivery}"),
        );
    }
    let request = match normalize_request(body.request) {
        Ok(request) => request,
        Err(message) => return crate::assistant_error(StatusCode::BAD_REQUEST, message),
    };
    let (store, session) = match session_for_scope(&state, &scope).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let key = session_scope_key(&scope);
    let displaced = state.turns.preempt_watchers(&key, "main");
    for watcher_id in displaced {
        state.watcher_presence.record_stop(
            &scope.id,
            &watcher_id,
            "human",
            "Stopped: the human sent a turn.",
        );
    }
    crate::note_human_watcher_activity(&state, &scope.id).await;
    state
        .watcher_presence
        .human_preempt(&scope.id, "Stopped: the human sent a turn.");
    let request_json = match serde_json::to_string(&request) {
        Ok(json) => json,
        Err(error) => {
            return crate::assistant_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("could not serialize pending request: {error}"),
            )
        }
    };
    let store_for_task = Arc::clone(&store);
    let session_id = session.id.clone();
    let key_for_task = key.clone();
    let text = if crate::assistant_compaction::is_compact_command(request.command.as_deref())
        && request.question.trim().is_empty()
    {
        "Compact the conversation".to_owned()
    } else {
        request.question.clone()
    };
    let delivery_owned = delivery.to_owned();
    let admitted = tokio::task::spawn_blocking(move || {
        store_for_task.admit_session_inbox(
            &session_id,
            &key_for_task,
            "main",
            &delivery_owned,
            &text,
            &request_json,
        )
    })
    .await;
    let item = match admitted {
        Ok(Ok(item)) => item,
        Ok(Err(error)) => {
            return crate::assistant_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("could not admit pending input: {error}"),
            )
        }
        Err(error) => {
            return crate::assistant_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("pending input task failed: {error}"),
            )
        }
    };
    publish_changed(&store, &session.id);
    spawn_pump(&state, &scope.id);
    Json(json!({
        "ok": true,
        "sessionId": session.id,
        "pending": pending_views(&[item])[0],
    }))
    .into_response()
}

/// GET /api/scopes/{id}/assistant/inbox - list pending human prompts.
pub(crate) async fn scoped_assistant_inbox_list(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let scope = match resolve_scope(&state, &id) {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let (store, session) = match session_for_scope(&state, &scope).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    match store.list_session_inbox(&session.id) {
        Ok(items) => Json(json!({ "pending": pending_views(&items) })).into_response(),
        Err(error) => crate::assistant_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not read pending inputs: {error}"),
        ),
    }
}

#[derive(Clone, Copy)]
enum InboxAction {
    Steer,
    Queue,
    Cancel,
}

async fn mutate_pending(
    state: &Arc<AppState>,
    id: &str,
    item_id: &str,
    action: InboxAction,
) -> Response {
    let scope = match resolve_scope(state, id) {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let (store, session) = match session_for_scope(state, &scope).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let item_id_owned = item_id.trim().to_owned();
    let store_for_task = Arc::clone(&store);
    let session_id = session.id.clone();
    let mutated = tokio::task::spawn_blocking(move || match action {
        InboxAction::Steer => store_for_task
            .update_session_inbox_delivery(&item_id_owned, "steer")
            .map(|item| (item, false)),
        InboxAction::Queue => store_for_task
            .update_session_inbox_delivery(&item_id_owned, "queue")
            .map(|item| (item, false)),
        InboxAction::Cancel => store_for_task
            .cancel_session_inbox(&item_id_owned)
            .map(|item| (item, true)),
    })
    .await;
    let (item, cancelled) = match mutated {
        Ok(Ok((Some(item), cancelled))) if item.assistant_session_id == session_id => {
            (item, cancelled)
        }
        Ok(Ok(_)) => {
            return crate::assistant_error(
                StatusCode::NOT_FOUND,
                format!("unknown pending input: {item_id}"),
            )
        }
        Ok(Err(error)) => {
            return crate::assistant_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("could not update pending input: {error}"),
            )
        }
        Err(error) => {
            return crate::assistant_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("pending input task failed: {error}"),
            )
        }
    };
    publish_changed(&store, &session.id);
    if cancelled {
        Json(json!({ "ok": true, "cancelled": true, "id": item.id })).into_response()
    } else {
        spawn_pump(state, &scope.id);
        Json(json!({
            "ok": true,
            "pending": pending_views(std::slice::from_ref(&item))[0],
        }))
        .into_response()
    }
}

/// POST /api/scopes/{id}/assistant/inbox/{item_id}/steer.
pub(crate) async fn scoped_assistant_inbox_steer(
    State(state): State<Arc<AppState>>,
    AxumPath((id, item_id)): AxumPath<(String, String)>,
) -> Response {
    mutate_pending(&state, &id, &item_id, InboxAction::Steer).await
}

/// POST /api/scopes/{id}/assistant/inbox/{item_id}/queue.
pub(crate) async fn scoped_assistant_inbox_queue(
    State(state): State<Arc<AppState>>,
    AxumPath((id, item_id)): AxumPath<(String, String)>,
) -> Response {
    mutate_pending(&state, &id, &item_id, InboxAction::Queue).await
}

/// POST /api/scopes/{id}/assistant/inbox/{item_id}/cancel.
pub(crate) async fn scoped_assistant_inbox_cancel(
    State(state): State<Arc<AppState>>,
    AxumPath((id, item_id)): AxumPath<(String, String)>,
) -> Response {
    mutate_pending(&state, &id, &item_id, InboxAction::Cancel).await
}

/// Cancels every live turn for one project scope and reports how many were live.
pub(crate) async fn cancel_scoped_assistant(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let scope = match resolve_scope(&state, &id) {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let Ok(root) = fnscope_store::canonical_root(&scope.scan_root) else {
        return crate::error_response(
            StatusCode::NOT_FOUND,
            "the project root could not be resolved".to_owned(),
        );
    };
    let controller_cancelled = state.turns.cancel_project(&session_scope_key(&scope));
    let run_cancelled = state.runs.cancel_root(&root);
    let cancelled = run_cancelled.max(controller_cancelled);
    Json(json!({ "ok": true, "cancelled": cancelled })).into_response()
}

/// Reads the active/queued main-conversation turns for one scope.
pub(crate) async fn scoped_assistant_status(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let scope = match resolve_scope(&state, &id) {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let status = state.turns.status(
        &session_scope_key(&scope),
        fnscope_store::MAIN_SESSION_OWNER,
    );
    Json(status).into_response()
}

/// Cancels one specific turn id when it belongs to the requested scope.
pub(crate) async fn cancel_scoped_turn(
    State(state): State<Arc<AppState>>,
    AxumPath((id, turn_id)): AxumPath<(String, String)>,
) -> Response {
    let scope = match resolve_scope(&state, &id) {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let turn_id = turn_id.trim();
    if turn_id.is_empty() {
        return crate::error_response(StatusCode::BAD_REQUEST, "turn id is required".to_owned());
    }
    let project_key = session_scope_key(&scope);
    if !state.turns.turn_belongs_to_project(turn_id, &project_key) {
        return crate::error_response(StatusCode::NOT_FOUND, format!("unknown turn: {turn_id}"));
    }
    let cancelled = state.turns.cancel_turn(turn_id);
    Json(json!({ "ok": true, "cancelled": cancelled })).into_response()
}
