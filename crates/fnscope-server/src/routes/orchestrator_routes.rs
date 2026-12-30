//! Recovery, question, wait and sub-agent routes for the durable orchestrator kernel.

use std::sync::Arc;

use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

use crate::agent::turns::TurnInfo;
use crate::assistant::AssistantRequest;
use crate::{AppState, ScopeConfig};

/// Recovery and question routes merged into the workspace router.
pub(crate) fn kernel_router() -> Router<Arc<AppState>> {
    Router::new()
        .route(
            "/api/scopes/{id}/turns/{turn_id}/cancel",
            post(crate::session::cancel_scoped_turn),
        )
        .route("/api/scopes/{id}/turns/suspended", get(suspended_turns))
        .route(
            "/api/scopes/{id}/turns/{turn_id}/discard",
            post(discard_suspended_turn),
        )
        .route(
            "/api/scopes/{id}/turns/{turn_id}/resume",
            post(resume_suspended_turn),
        )
        .route("/api/scopes/{id}/assistant/questions", get(list_questions))
        .route(
            "/api/scopes/{id}/assistant/questions/{question_id}/answer",
            post(answer_question),
        )
        .route("/api/scopes/{id}/assistant/waits", get(list_waits))
        .route(
            "/api/scopes/{id}/assistant/waits/{wait_id}/cancel",
            post(cancel_wait),
        )
        .route("/api/waits/event", post(publish_wait_event))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WaitEventBody {
    #[serde(default)]
    pub event: String,
    #[serde(default)]
    pub payload: serde_json::Value,
}

/// POST /api/waits/event - internal/webhook event feeding `wait.for { kind: "event" }`.
pub(crate) async fn publish_wait_event(Json(body): Json<WaitEventBody>) -> Response {
    let event = body.event.trim();
    if event.is_empty() {
        return crate::assistant_error(StatusCode::BAD_REQUEST, "event is required".to_owned());
    }
    crate::agent::waits::publish_event(event, body.payload);
    Json(json!({ "ok": true, "event": event })).into_response()
}

/// GET /api/scopes/{id}/assistant/waits - active waits for the main session.
pub(crate) async fn list_waits(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let scope = match resolve_scope(&state, &id) {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let store = match store_for(&state, &scope) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let key = crate::session::session_scope_key(&scope);
    let Ok(session) = store.get_or_create_assistant_session(&key) else {
        return crate::assistant_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "could not resolve the assistant session".to_owned(),
        );
    };
    match store.list_session_waits("waiting") {
        Ok(rows) => {
            let waits: Vec<_> = rows
                .into_iter()
                .filter(|row| row.assistant_session_id == session.id)
                .map(|row| {
                    json!({
                        "waitId": row.id,
                        "turnId": row.turn_id,
                        "kind": row.wait_kind,
                        "predicate": serde_json::from_str::<serde_json::Value>(&row.predicate_json).unwrap_or(serde_json::Value::Null),
                        "status": row.status,
                        "dueAt": row.due_at,
                        "createdAt": row.created_at,
                    })
                })
                .collect();
            Json(json!({ "waits": waits })).into_response()
        }
        Err(error) => crate::assistant_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not list waits: {error}"),
        ),
    }
}

/// POST /api/scopes/{id}/assistant/waits/{wait_id}/cancel - cancel an active wait.
pub(crate) async fn cancel_wait(
    State(state): State<Arc<AppState>>,
    AxumPath((id, wait_id)): AxumPath<(String, String)>,
) -> Response {
    let scope = match resolve_scope(&state, &id) {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let store = match store_for(&state, &scope) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let key = crate::session::session_scope_key(&scope);
    let Some(wait) = store.get_session_wait(&wait_id).ok().flatten() else {
        return crate::assistant_error(StatusCode::NOT_FOUND, "unknown wait".to_owned());
    };
    if wait.project_scope_id != key {
        return crate::assistant_error(StatusCode::NOT_FOUND, "unknown wait".to_owned());
    }
    match store.finish_session_wait(&wait_id, "cancelled", None) {
        Ok(true) => {
            Json(json!({ "ok": true, "waitId": wait_id, "status": "cancelled" })).into_response()
        }
        Ok(false) => {
            crate::assistant_error(StatusCode::CONFLICT, "wait is no longer active".to_owned())
        }
        Err(error) => crate::assistant_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not cancel wait: {error}"),
        ),
    }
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

fn store_for<'a>(
    state: &'a AppState,
    scope: &ScopeConfig,
) -> Result<Arc<fnscope_store::Store>, Response> {
    state
        .registry
        .store()
        .ok_or_else(|| crate::unknown_scope(&scope.id))
}

/// GET /api/scopes/{id}/turns/suspended - parked turns with checkpoint summaries.
pub(crate) async fn suspended_turns(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let scope = match resolve_scope(&state, &id) {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let store = match store_for(&state, &scope) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let key = crate::session::session_scope_key(&scope);
    let rows = match store.list_turns_by_status(&key, "suspended") {
        Ok(rows) => rows,
        Err(error) => {
            return crate::assistant_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("could not list suspended turns: {error}"),
            )
        }
    };
    let turns: Vec<_> = rows
        .into_iter()
        .map(|row| {
            let summary = store.turn_recovery_summary(&row.id).ok().flatten();
            let info = TurnInfo::from(row);
            json!({
                "id": info.id,
                "projectScopeId": info.project_scope_id,
                "ownerKey": info.owner_key,
                "origin": info.origin,
                "ownerKind": info.owner_kind,
                "status": info.status,
                "queuePolicy": info.queue_policy,
                "interruptPolicy": info.interrupt_policy,
                "queuedAt": info.queued_at,
                "startedAt": info.started_at,
                "checkpointSummary": summary,
                "resumeMode": if info.owner_kind == "watcher" { "read_only_only" } else { "confirm_then_continue" },
            })
        })
        .collect();
    Json(json!({ "turns": turns })).into_response()
}

/// POST /api/scopes/{id}/turns/{turn_id}/discard - explicitly drop one suspended turn.
pub(crate) async fn discard_suspended_turn(
    State(state): State<Arc<AppState>>,
    AxumPath((id, turn_id)): AxumPath<(String, String)>,
) -> Response {
    let scope = match resolve_scope(&state, &id) {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let store = match store_for(&state, &scope) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let Some(turn) = store.get_turn(&turn_id).ok().flatten() else {
        return crate::assistant_error(StatusCode::NOT_FOUND, "unknown turn".to_owned());
    };
    let key = crate::session::session_scope_key(&scope);
    if turn.project_scope_id != key {
        return crate::assistant_error(StatusCode::NOT_FOUND, "unknown turn".to_owned());
    }
    match store.discard_turn(&turn_id, "discarded by user after restart") {
        Ok(()) => Json(json!({ "ok": true, "discarded": true, "turnId": turn_id })).into_response(),
        Err(error) => crate::assistant_error(StatusCode::CONFLICT, error.to_string()),
    }
}

/// POST /api/scopes/{id}/turns/{turn_id}/resume - continue a parked turn from its checkpoint.
pub(crate) async fn resume_suspended_turn(
    State(state): State<Arc<AppState>>,
    AxumPath((id, turn_id)): AxumPath<(String, String)>,
) -> Response {
    let scope = match resolve_scope(&state, &id) {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let store = match store_for(&state, &scope) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let Some(turn) = store.get_turn(&turn_id).ok().flatten() else {
        return crate::assistant_error(StatusCode::NOT_FOUND, "unknown turn".to_owned());
    };
    let key = crate::session::session_scope_key(&scope);
    if turn.project_scope_id != key {
        return crate::assistant_error(StatusCode::NOT_FOUND, "unknown turn".to_owned());
    }
    if turn.status != "suspended" {
        return crate::assistant_error(
            StatusCode::CONFLICT,
            format!(
                "turn {turn_id} is not suspended (current status: {})",
                turn.status
            ),
        );
    }
    if let Err(error) = store.discard_turn(&turn_id, "resumed by user after restart") {
        return crate::assistant_error(StatusCode::CONFLICT, error.to_string());
    }
    let summary = store
        .turn_recovery_summary(&turn_id)
        .ok()
        .flatten()
        .unwrap_or_else(|| "Turn was parked after a server restart.".to_owned());
    let question = format!(
        "Resume the work from suspended turn {turn_id}. The server restarted before it finished. \
         Checkpoint: {summary}\n\
         First inspect the workspace to confirm what already happened, do not re-run destructive \
         commands or repeat completed mutations without asking, then continue the remaining work."
    );
    let request = AssistantRequest {
        question,
        mode: "build".to_owned(),
        access: "limited".to_owned(),
        agent_loop: true,
        ..AssistantRequest::default()
    };
    crate::answer_via_task(&state, &scope.id, request).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AnswerQuestionBody {
    #[serde(default)]
    pub answer: String,
    #[serde(default)]
    pub choice: Option<String>,
}

/// GET /api/scopes/{id}/assistant/questions - durable structured questions for this scope.
pub(crate) async fn list_questions(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let scope = match resolve_scope(&state, &id) {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let store = match store_for(&state, &scope) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let key = crate::session::session_scope_key(&scope);
    let Ok(session) = store.get_or_create_assistant_session(&key) else {
        return crate::assistant_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "could not resolve the assistant session".to_owned(),
        );
    };
    match store.list_ask_user_questions(&session.id) {
        Ok(rows) => {
            let questions: Vec<_> = rows
                .into_iter()
                .map(|row| {
                    json!({
                        "id": row.id,
                        "sessionId": row.assistant_session_id,
                        "turnId": row.turn_id,
                        "question": serde_json::from_str::<serde_json::Value>(&row.question_json).unwrap_or(serde_json::Value::Null),
                        "status": row.status,
                        "answer": row.answer_text,
                        "choice": row.answer_choice,
                        "createdAt": row.created_at,
                        "answeredAt": row.answered_at,
                    })
                })
                .collect();
            Json(json!({ "questions": questions })).into_response()
        }
        Err(error) => crate::assistant_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not list questions: {error}"),
        ),
    }
}

/// POST /api/scopes/{id}/assistant/questions/{question_id}/answer - resume from the answer.
pub(crate) async fn answer_question(
    State(state): State<Arc<AppState>>,
    AxumPath((id, question_id)): AxumPath<(String, String)>,
    Json(body): Json<AnswerQuestionBody>,
) -> Response {
    let scope = match resolve_scope(&state, &id) {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let store = match store_for(&state, &scope) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let Some(question) = store.get_ask_user_question(&question_id).ok().flatten() else {
        return crate::assistant_error(StatusCode::NOT_FOUND, "unknown question".to_owned());
    };
    let key = crate::session::session_scope_key(&scope);
    if question.project_scope_id != key || question.status != "pending" {
        return crate::assistant_error(
            StatusCode::CONFLICT,
            "question is not pending for this scope".to_owned(),
        );
    }
    let answer = body.answer.trim();
    let choice = body
        .choice
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if answer.is_empty() && choice.is_none() {
        return crate::assistant_error(
            StatusCode::BAD_REQUEST,
            "answer or choice is required".to_owned(),
        );
    }
    if let Err(error) = store.answer_ask_user_question(&question_id, answer, choice) {
        return crate::assistant_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not record the answer: {error}"),
        );
    }
    let prompt = format!(
        "The user answered question {question_id} from the paused turn {}.\nQuestion: {}\nAnswer: {}",
        question.turn_id,
        question.question_json,
        if answer.is_empty() {
            choice.unwrap_or_default().to_owned()
        } else {
            answer.to_owned()
        }
    );
    let request = AssistantRequest {
        question: prompt,
        mode: "build".to_owned(),
        access: "full".to_owned(),
        agent_loop: true,
        ..AssistantRequest::default()
    };
    crate::answer_via_task(&state, &scope.id, request).await
}
