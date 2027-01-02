//! HTTP routes for worker specialist profiles and per-project worker registry/scorecards.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, put},
    Json, Router,
};
use fnscope_store::{Store, WorkerProfile, DEFAULT_MAX_CONCURRENT_WORKERS};
use serde_json::{json, Value};
use std::sync::Arc;

use crate::{error_response, AppState};

use super::core::{bad_request, blocking_error, scope_store};

/// Router fragment merged into the strategy router to keep routing tables small.
pub(crate) fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route(
            "/api/worker-profiles",
            get(list_profiles).post(create_profile),
        )
        .route(
            "/api/worker-profiles/{id}",
            put(update_profile).delete(delete_profile),
        )
        .route("/api/scopes/{id}/workers", get(list_workers))
}

fn global_store(state: &AppState) -> Option<Arc<Store>> {
    state.registry.store()
}

fn text_field(body: &Value, key: &str, fallback: &str) -> String {
    body.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| fallback.to_owned())
}

fn string_list_field(body: &Value, key: &str, fallback: &[String]) -> Result<Vec<String>, String> {
    let Some(value) = body.get(key) else {
        return Ok(fallback.to_vec());
    };
    let Some(items) = value.as_array() else {
        return Err(format!("{key} must be an array of strings"));
    };
    Ok(items
        .iter()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect())
}

fn profile_from_body(
    body: &Value,
    existing: Option<&WorkerProfile>,
) -> Result<WorkerProfile, String> {
    let base = existing.cloned().unwrap_or_else(|| WorkerProfile {
        id: String::new(),
        name: String::new(),
        description: String::new(),
        instructions: String::new(),
        subagent_type: "build".to_owned(),
        model: String::new(),
        thinking: String::new(),
        skills: Vec::new(),
        allowed_tools: Vec::new(),
        max_concurrent: DEFAULT_MAX_CONCURRENT_WORKERS,
        builtin: false,
        created_at: String::new(),
        updated_at: String::new(),
    });
    let subagent_type = body
        .get("subagentType")
        .or_else(|| body.get("subagent_type"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| base.subagent_type.clone());
    let max_concurrent = body
        .get("maxConcurrent")
        .and_then(Value::as_i64)
        .unwrap_or(base.max_concurrent)
        .clamp(1, 16);
    Ok(WorkerProfile {
        id: base.id,
        name: text_field(body, "name", &base.name),
        description: text_field(body, "description", &base.description),
        instructions: text_field(body, "instructions", &base.instructions),
        subagent_type,
        model: text_field(body, "model", &base.model),
        thinking: text_field(body, "thinking", &base.thinking),
        skills: string_list_field(body, "skills", &base.skills)?,
        allowed_tools: string_list_field(body, "allowedTools", &base.allowed_tools)?,
        max_concurrent,
        builtin: false,
        created_at: base.created_at,
        updated_at: base.updated_at,
    })
}

/// GET /api/worker-profiles
async fn list_profiles(State(state): State<Arc<AppState>>) -> Response {
    let Some(store) = global_store(&state) else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    let listed = tokio::task::spawn_blocking(move || store.list_worker_profiles()).await;
    match listed {
        Ok(Ok(profiles)) => Json(json!({ "profiles": profiles })).into_response(),
        Ok(Err(error)) => bad_request(format!("could not list worker profiles: {error}")),
        Err(error) => blocking_error("worker profile task failed", error),
    }
}

/// POST /api/worker-profiles
async fn create_profile(State(state): State<Arc<AppState>>, Json(body): Json<Value>) -> Response {
    let Some(store) = global_store(&state) else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    let profile = match profile_from_body(&body, None) {
        Ok(profile) => profile,
        Err(error) => return bad_request(error),
    };
    let created = tokio::task::spawn_blocking(move || store.create_worker_profile(&profile)).await;
    match created {
        Ok(Ok(profile)) => Json(profile).into_response(),
        Ok(Err(error)) => bad_request(format!("could not create worker profile: {error}")),
        Err(error) => blocking_error("worker profile task failed", error),
    }
}

/// PUT /api/worker-profiles/{id}
async fn update_profile(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> Response {
    let Some(store) = global_store(&state) else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    let existing = match store.get_worker_profile(&id) {
        Ok(Some(profile)) => profile,
        Ok(None) => {
            return error_response(StatusCode::NOT_FOUND, "worker profile not found".to_owned())
        }
        Err(error) => return bad_request(format!("could not read worker profile: {error}")),
    };
    let profile = match profile_from_body(&body, Some(&existing)) {
        Ok(profile) => profile,
        Err(error) => return bad_request(error),
    };
    let updated =
        tokio::task::spawn_blocking(move || store.update_worker_profile(&id, &profile)).await;
    match updated {
        Ok(Ok(Some(profile))) => Json(profile).into_response(),
        Ok(Ok(None)) => {
            error_response(StatusCode::NOT_FOUND, "worker profile not found".to_owned())
        }
        Ok(Err(error)) => bad_request(format!("could not update worker profile: {error}")),
        Err(error) => blocking_error("worker profile task failed", error),
    }
}

/// DELETE /api/worker-profiles/{id}
async fn delete_profile(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    let Some(store) = global_store(&state) else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    let profile_id = id.clone();
    let deleted = tokio::task::spawn_blocking(move || store.delete_worker_profile(&id)).await;
    match deleted {
        Ok(Ok(true)) => Json(json!({ "ok": true, "deleted": profile_id })).into_response(),
        Ok(Ok(false)) => {
            error_response(StatusCode::NOT_FOUND, "worker profile not found".to_owned())
        }
        Ok(Err(error)) => bad_request(format!("could not delete worker profile: {error}")),
        Err(error) => blocking_error("worker profile task failed", error),
    }
}

/// GET /api/scopes/{id}/workers — assignments with session state and scorecards.
async fn list_workers(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    let (store, root) = match scope_store(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let listed = tokio::task::spawn_blocking(move || {
        let assignments = store.list_worker_assignments(&root)?;
        let sessions = store.list_agent_sessions(&root)?;
        Ok::<_, anyhow::Error>((assignments, sessions))
    })
    .await;
    match listed {
        Ok(Ok((assignments, sessions))) => {
            let workers: Vec<Value> = assignments
                .into_iter()
                .map(|assignment| {
                    let session = sessions
                        .iter()
                        .find(|session| session.id == assignment.session_id);
                    json!({
                        "sessionId": assignment.session_id,
                        "label": session.map(|s| s.label.clone()),
                        "sessionStatus": session.map(|s| s.status.clone()),
                        "interactionMode": session.map(|s| s.interaction_mode.clone()),
                        "profileId": assignment.profile_id,
                        "paused": assignment.paused,
                        "status": assignment.status,
                        "leaseKey": assignment.lease_key,
                        "skills": assignment.skills,
                        "allowedTools": assignment.allowed_tools,
                        "scorecard": {
                            "turnsStarted": assignment.turns_started,
                            "turnsCompleted": assignment.turns_completed,
                            "failures": assignment.failures,
                            "lastError": assignment.last_error,
                            "lastRunAt": assignment.last_run_at,
                        },
                        "createdAt": assignment.created_at,
                        "updatedAt": assignment.updated_at,
                    })
                })
                .collect();
            Json(json!({ "workers": workers })).into_response()
        }
        Ok(Err(error)) => bad_request(format!("could not list workers: {error}")),
        Err(error) => blocking_error("worker registry task failed", error),
    }
}
