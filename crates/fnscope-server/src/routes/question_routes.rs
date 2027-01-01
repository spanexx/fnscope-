//! Durable structured-question routes: list, OpenCode-style answer, reject.

use std::path::Path as FsPath;
use std::sync::Arc;

use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::agent::question_payload::{
    encode_answers, format_answer_prompt, normalize_reply_answers, questions_from_payload,
    QuestionPrompt,
};
use crate::assistant::AssistantRequest;
use crate::session::session_scope_key;
use crate::{AppState, ScopeConfig};

/// Question routes merged into the workspace router.
pub(super) fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/scopes/{id}/assistant/questions", get(list_questions))
        .route(
            "/api/scopes/{id}/assistant/questions/{question_id}/answer",
            post(answer_question),
        )
        .route(
            "/api/scopes/{id}/assistant/questions/{question_id}/reject",
            post(reject_question),
        )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AnswerQuestionBody {
    /// OpenCode parity: ordered answers, each an array of selected labels/custom text.
    #[serde(default)]
    pub answers: Option<Vec<Vec<String>>>,
    /// Legacy single-answer field.
    #[serde(default)]
    pub answer: String,
    /// Legacy selected option label.
    #[serde(default)]
    pub choice: Option<String>,
}

fn scope_matches(scope: &ScopeConfig, stored: &str) -> bool {
    if stored == scope.id || stored == session_scope_key(scope) {
        return true;
    }
    if let Ok(root) = fnscope_store::canonical_root(&scope.scan_root) {
        if stored == root {
            return true;
        }
    }
    if let Some(project_root) = scope.project_root.as_deref() {
        if stored == project_root.replace('\\', "/") {
            return true;
        }
        if let Ok(root) = fnscope_store::canonical_root(FsPath::new(project_root)) {
            if stored == root {
                return true;
            }
        }
    }
    false
}

fn legacy_view(payload: &Value, questions: &[QuestionPrompt]) -> Value {
    if payload.get("question").and_then(Value::as_str).is_some() {
        return payload.clone();
    }
    let mut view = payload.clone();
    if let Some(first) = questions.first() {
        view["header"] = json!(first.header);
        view["question"] = json!(first.question);
        view["options"] = serde_json::to_value(&first.options).unwrap_or(Value::Null);
        view["multiple"] = json!(first.multiple);
        view["freeText"] = json!(first.custom);
    }
    view
}

fn legacy_answers(
    answers_json: Option<&str>,
    status: &str,
    answer_text: Option<&str>,
    answer_choice: Option<&str>,
) -> Option<Vec<Vec<String>>> {
    if let Some(raw) = answers_json {
        return serde_json::from_str::<Vec<Vec<String>>>(raw).ok();
    }
    if status != "answered" {
        return None;
    }
    let text = answer_text.map(str::trim).filter(|value| !value.is_empty());
    let choice = answer_choice
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let value = text.or(choice)?;
    Some(vec![vec![value.to_owned()]])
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
    let key = session_scope_key(&scope);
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
                    let payload: Value =
                        serde_json::from_str(&row.question_json).unwrap_or(Value::Null);
                    let prompts = questions_from_payload(&payload);
                    let view = legacy_view(&payload, &prompts);
                    let answers = legacy_answers(
                        row.answers_json.as_deref(),
                        &row.status,
                        row.answer_text.as_deref(),
                        row.answer_choice.as_deref(),
                    );
                    json!({
                        "id": row.id,
                        "sessionId": row.assistant_session_id,
                        "ownerKey": row.owner_key,
                        "turnId": row.turn_id,
                        "question": view,
                        "questions": prompts,
                        "status": row.status,
                        "answer": row.answer_text,
                        "choice": row.answer_choice,
                        "answers": answers,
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

/// POST /api/scopes/{id}/assistant/questions/{question_id}/answer - resume from the answers.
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
    if !scope_matches(&scope, &question.project_scope_id) {
        return crate::assistant_error(StatusCode::NOT_FOUND, "unknown question".to_owned());
    }
    if question.status != "pending" {
        return crate::assistant_error(
            StatusCode::CONFLICT,
            format!(
                "question is no longer pending (status: {})",
                question.status
            ),
        );
    }
    let payload: Value = serde_json::from_str(&question.question_json).unwrap_or(Value::Null);
    let prompts = questions_from_payload(&payload);
    if prompts.is_empty() {
        return crate::assistant_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "question payload is invalid".to_owned(),
        );
    }
    let answers = match normalize_reply_answers(
        body.answers.as_ref(),
        &body.answer,
        body.choice.as_deref(),
        prompts.len(),
    ) {
        Ok(answers) => answers,
        Err(message) => return crate::assistant_error(StatusCode::BAD_REQUEST, message),
    };
    let encoded = encode_answers(&answers);
    let answer_text = answers
        .first()
        .map(|answer| answer.join(", "))
        .unwrap_or_default();
    let answer_choice = answers
        .first()
        .and_then(|answer| answer.first())
        .map(String::as_str);
    match store.answer_ask_user_questions(&question_id, Some(&encoded), &answer_text, answer_choice)
    {
        Ok(true) => {}
        Ok(false) => {
            return crate::assistant_error(
                StatusCode::CONFLICT,
                "question is no longer pending".to_owned(),
            )
        }
        Err(error) => {
            return crate::assistant_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("could not record the answer: {error}"),
            )
        }
    }
    publish_question_resolution(&store, &question, &prompts, &answers, "answered");
    let prompt = format_answer_prompt(&question_id, &question.turn_id, &prompts, &answers);
    let request = AssistantRequest {
        question: prompt,
        mode: "build".to_owned(),
        access: "full".to_owned(),
        agent_loop: true,
        ..AssistantRequest::default()
    };
    let response = crate::answer_via_task(&state, &scope.id, request).await;
    if response.status().is_success() {
        let _ = store.supersede_pending_ask_user_questions(
            &question.assistant_session_id,
            Some(&question_id),
        );
    } else {
        let _ = store.reopen_ask_user_question(&question_id);
    }
    response
}

/// POST /api/scopes/{id}/assistant/questions/{question_id}/reject - dismiss without answers.
pub(crate) async fn reject_question(
    State(state): State<Arc<AppState>>,
    AxumPath((id, question_id)): AxumPath<(String, String)>,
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
    if !scope_matches(&scope, &question.project_scope_id) {
        return crate::assistant_error(StatusCode::NOT_FOUND, "unknown question".to_owned());
    }
    if question.status != "pending" {
        return crate::assistant_error(
            StatusCode::CONFLICT,
            format!(
                "question is no longer pending (status: {})",
                question.status
            ),
        );
    }
    match store.reject_ask_user_question(&question_id, None) {
        Ok(true) => {
            let payload: Value =
                serde_json::from_str(&question.question_json).unwrap_or(Value::Null);
            let prompts = questions_from_payload(&payload);
            publish_question_resolution(&store, &question, &prompts, &[], "rejected");
            let _ = store.supersede_pending_ask_user_questions(
                &question.assistant_session_id,
                Some(&question_id),
            );
            Json(json!({ "ok": true, "questionId": question_id, "status": "rejected" }))
                .into_response()
        }
        Ok(false) => crate::assistant_error(
            StatusCode::CONFLICT,
            "question is no longer pending".to_owned(),
        ),
        Err(error) => crate::assistant_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not dismiss question: {error}"),
        ),
    }
}

/// Appends a durable `QuestionAnswered` event to the asking turn's scope so
/// timelines anchor the answered summary where the question was asked.
fn publish_question_resolution(
    store: &Arc<fnscope_store::Store>,
    question: &fnscope_store::AskUserQuestionRecord,
    prompts: &[QuestionPrompt],
    answers: &[Vec<String>],
    status: &str,
) {
    let Ok(Some(turn)) = store.get_turn(&question.turn_id) else {
        return;
    };
    let Some(scope_id) = turn.scope_id.as_deref() else {
        return;
    };
    let payload = json!({
        "questionId": question.id,
        "turnId": question.turn_id,
        "status": status,
        "questions": prompts,
        "answers": answers,
    });
    if let Ok(stored) = store.append_agent_event(
        &question.assistant_session_id,
        scope_id,
        "QuestionAnswered",
        None,
        &payload.to_string(),
    ) {
        crate::agent::stream::publish(&question.assistant_session_id, &stored);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn question_scope_matching_accepts_registry_id_and_canonical_root() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("fnscope-question-scope-{stamp}"));
        std::fs::create_dir_all(&root).expect("root");
        let canonical = fnscope_store::canonical_root(&root).expect("canonical");
        let scope = ScopeConfig {
            id: "project-test".to_owned(),
            label: "Test".to_owned(),
            note: String::new(),
            scan_root: root.clone(),
            display_root: "test".to_owned(),
            manifest_path: std::path::PathBuf::new(),
            project_root: Some(canonical.clone()),
            default_function_id: None,
            invoke_mode: Some(crate::InvokeMode::Simulate),
        };
        assert!(scope_matches(&scope, "project-test"));
        assert!(scope_matches(&scope, &canonical));
        assert!(!scope_matches(&scope, "/other/project"));
        let _ = std::fs::remove_dir_all(root);
    }
}
