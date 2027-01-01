//! HTTP routes for `.agents/strategy.yaml` save/validate/detach and archived skills.

use axum::{
    body::Bytes,
    extract::{Path, State},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use fnscope_model::StrategyManifest;
use serde_json::{json, Value};
use std::path::Path as FsPath;
use std::sync::Arc;

use crate::AppState;

use super::core::{bad_request, blocking_error, scope_store};
use super::helpers::list_strategies;

/// Router fragment merged into the main table so `routing.rs` stays within its cap.
pub(crate) fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/strategies", get(list_strategies))
        .route(
            "/api/scopes/{id}/strategy",
            get(get_strategy).put(put_strategy).delete(delete_strategy),
        )
        .route(
            "/api/scopes/{id}/strategy/validate",
            post(validate_strategy),
        )
        .route(
            "/api/scopes/{id}/skills/archived",
            get(list_archived_skills),
        )
}

/// Parses a raw YAML body, `{ "yaml": "..." }` or a JSON manifest object.
fn manifest_yaml_from_body(body: &[u8]) -> Result<String, String> {
    let text =
        std::str::from_utf8(body).map_err(|_| "strategy manifest body must be UTF-8".to_owned())?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("strategy manifest body is empty".to_owned());
    }
    if trimmed.starts_with('{') {
        let value: Value = serde_json::from_str(trimmed)
            .map_err(|error| format!("invalid strategy JSON body: {error}"))?;
        if let Some(object) = value.as_object() {
            if object.len() == 1 && object.contains_key("yaml") {
                return object
                    .get("yaml")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .ok_or_else(|| "yaml must be a string".to_owned());
            }
        }
        let manifest: StrategyManifest = serde_json::from_value(value)
            .map_err(|error| format!("invalid strategy manifest: {error}"))?;
        return fnscope_model::render_strategy_manifest(&manifest);
    }
    Ok(text.to_owned())
}

/// GET /api/scopes/{id}/strategy — manifest status, effective state and archived skills.
async fn get_strategy(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    let (store, root) = match scope_store(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let loaded = tokio::task::spawn_blocking(move || {
        let root = FsPath::new(&root);
        let manifest = store.strategy_manifest_status(root)?;
        let state = store.goal_state(root)?;
        let archived_skills = store.list_archived_skills(root)?;
        Ok::<_, anyhow::Error>((manifest, state, archived_skills))
    })
    .await;
    match loaded {
        Ok(Ok((manifest, state, archived_skills))) => Json(json!({
            "manifest": manifest,
            "state": state,
            "archivedSkills": archived_skills,
        }))
        .into_response(),
        Ok(Err(error)) => bad_request(format!("could not read strategy: {error}")),
        Err(error) => blocking_error("strategy task failed", error),
    }
}

/// PUT /api/scopes/{id}/strategy — validate and save `.agents/strategy.yaml`.
async fn put_strategy(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    let (store, root) = match scope_store(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let yaml = match manifest_yaml_from_body(&body) {
        Ok(yaml) => yaml,
        Err(error) => return bad_request(error),
    };
    let saved = tokio::task::spawn_blocking(move || {
        store.save_strategy_manifest(FsPath::new(&root), &yaml)
    })
    .await;
    match saved {
        Ok(Ok(outcome)) => Json(json!({
            "ok": true,
            "manifest": outcome.manifest,
            "state": outcome.state,
            "archivedSkills": outcome.archived_skills,
            "replaced": outcome.replaced,
        }))
        .into_response(),
        Ok(Err(error)) => bad_request(format!("could not save strategy manifest: {error}")),
        Err(error) => blocking_error("strategy task failed", error),
    }
}

/// POST /api/scopes/{id}/strategy/validate — validate candidate YAML without writing.
async fn validate_strategy(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    let (store, root) = match scope_store(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let yaml = match manifest_yaml_from_body(&body) {
        Ok(yaml) => yaml,
        Err(error) => return bad_request(error),
    };
    let validated = tokio::task::spawn_blocking(move || {
        store.validate_strategy_manifest_yaml(FsPath::new(&root), &yaml)
    })
    .await;
    match validated {
        Ok(Ok(manifest)) => Json(json!({ "ok": true, "manifest": manifest })).into_response(),
        Ok(Err(error)) => bad_request(format!("could not validate strategy manifest: {error}")),
        Err(error) => blocking_error("strategy task failed", error),
    }
}

/// DELETE /api/scopes/{id}/strategy — detach the manifest and fall back to the default.
async fn delete_strategy(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    let (store, root) = match scope_store(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let detached =
        tokio::task::spawn_blocking(move || store.detach_strategy_manifest(FsPath::new(&root)))
            .await;
    match detached {
        Ok(Ok(outcome)) => Json(json!({
            "ok": true,
            "detached": outcome.detached,
            "manifest": outcome.manifest,
            "state": outcome.state,
            "archivedSkills": outcome.archived_skills,
        }))
        .into_response(),
        Ok(Err(error)) => bad_request(format!("could not detach strategy: {error}")),
        Err(error) => blocking_error("strategy task failed", error),
    }
}

/// GET /api/scopes/{id}/skills/archived — preserved archived custom skills.
async fn list_archived_skills(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    let (store, root) = match scope_store(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let loaded =
        tokio::task::spawn_blocking(move || store.list_archived_skills(FsPath::new(&root))).await;
    match loaded {
        Ok(Ok(archived_skills)) => {
            Json(json!({ "ok": true, "archivedSkills": archived_skills })).into_response()
        }
        Ok(Err(error)) => bad_request(format!("could not list archived skills: {error}")),
        Err(error) => blocking_error("strategy task failed", error),
    }
}
