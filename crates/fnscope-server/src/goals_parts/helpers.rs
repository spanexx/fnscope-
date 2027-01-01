use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use fnscope_model::{parse_goal_text, PlanRecord};
use fnscope_store::Store;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path as FsPath;
use std::sync::Arc;

use crate::{error_response, schema_scope, AppState};

use super::core::*;

/// GET /api/scopes/{id}/plans/{plan_id}
pub(crate) async fn plan_detail(
    State(state): State<Arc<AppState>>,
    Path((id, plan_id)): Path<(String, String)>,
) -> Response {
    let (store, root) = match scope_store(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let loaded =
        tokio::task::spawn_blocking(move || store.get_plan(FsPath::new(&root), &plan_id)).await;
    match loaded {
        Ok(Ok(Some(plan))) => Json(plan).into_response(),
        Ok(Ok(None)) => error_response(StatusCode::NOT_FOUND, "plan not found".to_owned()),
        Ok(Err(error)) => bad_request(format!("could not read plan: {error}")),
        Err(error) => blocking_error("plan task failed", error),
    }
}

/// POST /api/scopes/{id}/plans — create or replace a plan.
pub(crate) async fn save_plan(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(plan): Json<PlanRecord>,
) -> Response {
    let (store, root) = match scope_store(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let saved =
        tokio::task::spawn_blocking(move || store.save_plan(FsPath::new(&root), &plan)).await;
    match saved {
        Ok(Ok(plan)) => Json(plan).into_response(),
        Ok(Err(error)) => bad_request(format!("could not save plan: {error}")),
        Err(error) => blocking_error("plan task failed", error),
    }
}

/// DELETE /api/scopes/{id}/plans/{plan_id}
pub(crate) async fn delete_plan(
    State(state): State<Arc<AppState>>,
    Path((id, plan_id)): Path<(String, String)>,
) -> Response {
    let (store, root) = match scope_store(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let plan_for_reply = plan_id.clone();
    let deleted =
        tokio::task::spawn_blocking(move || store.delete_plan(FsPath::new(&root), &plan_id)).await;
    match deleted {
        Ok(Ok(true)) => Json(json!({ "ok": true, "deleted": plan_for_reply })).into_response(),
        Ok(Ok(false)) => error_response(StatusCode::NOT_FOUND, "plan not found".to_owned()),
        Ok(Err(error)) => bad_request(format!("could not delete plan: {error}")),
        Err(error) => blocking_error("plan task failed", error),
    }
}

/// GET /api/scopes/{id}/goal-state
pub(crate) async fn get_goal_state(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    let (store, root) = match scope_store(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let loaded = tokio::task::spawn_blocking(move || store.goal_state(FsPath::new(&root))).await;
    match loaded {
        Ok(Ok(state)) => Json(state).into_response(),
        Ok(Err(error)) => bad_request(format!("could not read goal state: {error}")),
        Err(error) => blocking_error("goal task failed", error),
    }
}

/// PUT /api/scopes/{id}/goal-state — select active goal/skill.
pub(crate) async fn put_goal_state(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> Response {
    let (store, root) = match scope_store(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let active_goal: Option<String> = match body.get("activeGoalId") {
        None => None,
        Some(Value::Null) => Some(String::new()),
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => return bad_request("activeGoalId must be a string or null"),
    };
    let active_skill: Option<String> = match body.get("activeSkillId") {
        None => None,
        Some(Value::Null) => Some(String::new()),
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => return bad_request("activeSkillId must be a string"),
    };
    let active_strategy: Option<String> = match body.get("activeStrategyId") {
        None => None,
        Some(Value::Null) => Some(String::new()),
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => return bad_request("activeStrategyId must be a string"),
    };
    let updated = tokio::task::spawn_blocking(move || {
        store.set_goal_state_with_strategy(
            FsPath::new(&root),
            active_goal.as_deref(),
            active_skill.as_deref(),
            active_strategy.as_deref(),
        )
    })
    .await;
    match updated {
        Ok(Ok(state)) => Json(state).into_response(),
        Ok(Err(error)) => bad_request(format!("could not update goal state: {error}")),
        Err(error) => blocking_error("goal task failed", error),
    }
}

/// GET /api/strategies?scopeId=... — built-in plus project custom execution plugins.
pub(crate) async fn list_strategies(
    State(state): State<Arc<AppState>>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let scope_id = query
        .get("scopeId")
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let Some(scope_id) = scope_id else {
        return Json(json!({
            "strategies": fnscope_model::builtin_strategies(),
            "activeStrategyId": fnscope_model::DEFAULT_STRATEGY_ID,
            "manifest": fnscope_model::default_strategy_manifest_status(),
            "archivedSkills": [],
        }))
        .into_response();
    };
    let (store, root) = match scope_store(&state, &scope_id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let loaded = tokio::task::spawn_blocking(move || {
        let root = FsPath::new(&root);
        let strategies = store.list_execution_strategies(root)?;
        let state = store.goal_state(root)?;
        let manifest = store.strategy_manifest_status(root)?;
        let archived_skills = store.list_archived_skills(root)?;
        Ok::<_, anyhow::Error>((
            strategies,
            state.active_strategy_id,
            manifest,
            archived_skills,
        ))
    })
    .await;
    match loaded {
        Ok(Ok((strategies, active, manifest, archived_skills))) => Json(json!({
            "strategies": strategies,
            "activeStrategyId": active,
            "manifest": manifest,
            "archivedSkills": archived_skills,
        }))
        .into_response(),
        Ok(Err(error)) => bad_request(format!("could not list strategies: {error}")),
        Err(error) => blocking_error("strategy task failed", error),
    }
}
