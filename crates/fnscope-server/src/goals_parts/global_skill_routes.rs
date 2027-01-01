//! HTTP routes for user-global skills, promotion gate proposals and effective precedence.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post, put},
    Json, Router,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path as FsPath;
use std::sync::Arc;

use crate::{error_response, AppState};

use super::core::{bad_request, blocking_error, scope_store};

/// Router fragment merged into the strategy router so `routing.rs` stays small.
pub(crate) fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route(
            "/api/skills/global",
            get(list_global_skills).post(create_global_skill),
        )
        .route(
            "/api/skills/global/{id}",
            put(update_global_skill).delete(delete_global_skill),
        )
        .route("/api/skill-promotions", get(list_promotions))
        .route(
            "/api/scopes/{id}/skills/{skill_id}/promote",
            post(propose_promotion),
        )
        .route(
            "/api/skill-promotions/{promotion_id}/approve",
            post(approve_promotion),
        )
        .route(
            "/api/skill-promotions/{promotion_id}/reject",
            post(reject_promotion),
        )
        .route("/api/scopes/{id}/effective-skills", get(effective_skills))
}

fn skill_fields(body: &Value) -> (String, String, String) {
    (
        body.get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        body.get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        body.get("instructions")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
    )
}

/// GET /api/skills/global
async fn list_global_skills(State(state): State<Arc<AppState>>) -> Response {
    let list = {
        let Some((store, _)) = scope_store_any(&state) else {
            return error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "the system store is unavailable".to_owned(),
            );
        };
        tokio::task::spawn_blocking(move || store.list_global_skills()).await
    };
    match list {
        Ok(Ok(skills)) => Json(json!({ "skills": skills })).into_response(),
        Ok(Err(error)) => bad_request(format!("could not list global skills: {error}")),
        Err(error) => blocking_error("global skill task failed", error),
    }
}

/// POST /api/skills/global
async fn create_global_skill(
    State(state): State<Arc<AppState>>,
    Json(body): Json<Value>,
) -> Response {
    let Some((store, _)) = scope_store_any(&state) else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    let (name, description, instructions) = skill_fields(&body);
    let created = tokio::task::spawn_blocking(move || {
        store.create_global_skill(&name, &description, &instructions)
    })
    .await;
    match created {
        Ok(Ok(skill)) => Json(skill).into_response(),
        Ok(Err(error)) => bad_request(format!("could not create global skill: {error}")),
        Err(error) => blocking_error("global skill task failed", error),
    }
}

/// PUT /api/skills/global/{id}
async fn update_global_skill(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> Response {
    let Some((store, _)) = scope_store_any(&state) else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    let (name, description, instructions) = skill_fields(&body);
    let updated = tokio::task::spawn_blocking(move || {
        store.update_global_skill(&id, &name, &description, &instructions)
    })
    .await;
    match updated {
        Ok(Ok(Some(skill))) => Json(skill).into_response(),
        Ok(Ok(None)) => error_response(StatusCode::NOT_FOUND, "global skill not found".to_owned()),
        Ok(Err(error)) => bad_request(format!("could not update global skill: {error}")),
        Err(error) => blocking_error("global skill task failed", error),
    }
}

/// DELETE /api/skills/global/{id}
async fn delete_global_skill(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    let Some((store, _)) = scope_store_any(&state) else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    let skill_id = id.clone();
    let deleted = tokio::task::spawn_blocking(move || store.delete_global_skill(&id)).await;
    match deleted {
        Ok(Ok(true)) => Json(json!({ "ok": true, "deleted": skill_id })).into_response(),
        Ok(Ok(false)) => error_response(StatusCode::NOT_FOUND, "global skill not found".to_owned()),
        Ok(Err(error)) => bad_request(format!("could not delete global skill: {error}")),
        Err(error) => blocking_error("global skill task failed", error),
    }
}

/// GET /api/skill-promotions?status=
async fn list_promotions(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let Some((store, _)) = scope_store_any(&state) else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    let status = params.get("status").cloned();
    let listed =
        tokio::task::spawn_blocking(move || store.list_skill_promotions(status.as_deref())).await;
    match listed {
        Ok(Ok(promotions)) => Json(json!({ "promotions": promotions })).into_response(),
        Ok(Err(error)) => bad_request(format!("could not list skill promotions: {error}")),
        Err(error) => blocking_error("skill promotion task failed", error),
    }
}

/// POST /api/scopes/{id}/skills/{skill_id}/promote — propose a global promotion.
async fn propose_promotion(
    State(state): State<Arc<AppState>>,
    Path((id, skill_id)): Path<(String, String)>,
) -> Response {
    let (store, root) = match scope_store(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let proposed = tokio::task::spawn_blocking(move || {
        store.propose_skill_promotion(FsPath::new(&root), &skill_id)
    })
    .await;
    match proposed {
        Ok(Ok(promotion)) => Json(promotion).into_response(),
        Ok(Err(error)) => bad_request(format!("could not propose skill promotion: {error}")),
        Err(error) => blocking_error("skill promotion task failed", error),
    }
}

/// POST /api/skill-promotions/{promotion_id}/approve — writes/updates the global skill.
async fn approve_promotion(
    State(state): State<Arc<AppState>>,
    Path(promotion_id): Path<String>,
) -> Response {
    let Some((store, _)) = scope_store_any(&state) else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    let approved =
        tokio::task::spawn_blocking(move || store.approve_skill_promotion(&promotion_id)).await;
    match approved {
        Ok(Ok(promotion)) => Json(promotion).into_response(),
        Ok(Err(error)) => bad_request(format!("could not approve skill promotion: {error}")),
        Err(error) => blocking_error("skill promotion task failed", error),
    }
}

/// POST /api/skill-promotions/{promotion_id}/reject
async fn reject_promotion(
    State(state): State<Arc<AppState>>,
    Path(promotion_id): Path<String>,
) -> Response {
    let Some((store, _)) = scope_store_any(&state) else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    let rejected =
        tokio::task::spawn_blocking(move || store.reject_skill_promotion(&promotion_id)).await;
    match rejected {
        Ok(Ok(promotion)) => Json(promotion).into_response(),
        Ok(Err(error)) => bad_request(format!("could not reject skill promotion: {error}")),
        Err(error) => blocking_error("skill promotion task failed", error),
    }
}

/// GET /api/scopes/{id}/effective-skills — merged skills with provenance and conflicts.
async fn effective_skills(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    let (store, root) = match scope_store(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let loaded =
        tokio::task::spawn_blocking(move || store.effective_skills(FsPath::new(&root))).await;
    match loaded {
        Ok(Ok(effective)) => Json(effective).into_response(),
        Ok(Err(error)) => bad_request(format!("could not resolve effective skills: {error}")),
        Err(error) => blocking_error("effective skill task failed", error),
    }
}

/// Returns the store shared by every scope (global skill routes are not project-scoped).
fn scope_store_any(state: &AppState) -> Option<(Arc<fnscope_store::Store>, String)> {
    let store = state.registry.store()?;
    Some((store, String::new()))
}
