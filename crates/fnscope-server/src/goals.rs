//! HTTP routes for user-owned goals, detachable concepts and per-patch plans.
//!
//! Every handler resolves the scope through the same store-backed project root as
//! schemas and drafts, so the agent tools and the browser read one truth.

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

/// Resolves a scope id to its store and canonical project root.
fn scope_store(state: &AppState, id: &str) -> std::result::Result<(Arc<Store>, String), Response> {
    schema_scope(state, id)
}

/// Parses `{title,intent,constraints}` or `{text}` into goal fields.
fn goal_import_fields(body: &Value) -> std::result::Result<(String, String, Vec<String>), String> {
    if let Some(text) = body.get("text").and_then(Value::as_str) {
        let (title, intent, constraints) = parse_goal_text(text);
        if title.trim().is_empty() || intent.trim().is_empty() {
            return Err("goal text needs a title line and an intent".to_owned());
        }
        return Ok((title, intent, constraints));
    }
    let title = body
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    let intent = body
        .get("intent")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    if title.is_empty() || intent.is_empty() {
        return Err("title and intent are required".to_owned());
    }
    let constraints = parse_constraint_value(body.get("constraints"));
    Ok((title, intent, constraints))
}

/// Accepts constraints as a string array or a newline-separated string.
fn parse_constraint_value(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_owned)
            .collect(),
        Some(Value::String(text)) => text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

fn blocking_error(label: &str, error: impl std::fmt::Display) -> Response {
    error_response(
        StatusCode::INTERNAL_SERVER_ERROR,
        format!("{label}: {error}"),
    )
}

fn bad_request(error: impl std::fmt::Display) -> Response {
    error_response(StatusCode::BAD_REQUEST, error.to_string())
}

/// GET /api/scopes/{id}/goals
pub(crate) async fn list_goals(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    let (store, root) = match scope_store(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let loaded = tokio::task::spawn_blocking(move || {
        let goals = store.list_goals(FsPath::new(&root))?;
        let state = store.goal_state(FsPath::new(&root))?;
        Ok::<_, anyhow::Error>((goals, state))
    })
    .await;
    match loaded {
        Ok(Ok((goals, state))) => Json(json!({ "goals": goals, "state": state })).into_response(),
        Ok(Err(error)) => bad_request(format!("could not list goals: {error}")),
        Err(error) => blocking_error("goal task failed", error),
    }
}

/// POST /api/scopes/{id}/goals — import a goal and activate it.
pub(crate) async fn create_goal(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> Response {
    let (store, root) = match scope_store(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let (title, intent, constraints) = match goal_import_fields(&body) {
        Ok(fields) => fields,
        Err(message) => return bad_request(message),
    };
    let note = body
        .get("note")
        .and_then(Value::as_str)
        .unwrap_or("imported")
        .to_owned();
    let created = tokio::task::spawn_blocking(move || {
        let goal = store.create_goal(FsPath::new(&root), &title, &intent, constraints, &note)?;
        let state = store.set_goal_state(FsPath::new(&root), Some(&goal.id), None)?;
        Ok::<_, anyhow::Error>((goal, state))
    })
    .await;
    match created {
        Ok(Ok((goal, state))) => Json(json!({ "goal": goal, "state": state })).into_response(),
        Ok(Err(error)) => bad_request(format!("could not create goal: {error}")),
        Err(error) => blocking_error("goal task failed", error),
    }
}

/// GET /api/scopes/{id}/goals/{goal_id} — goal, its revisions and plans.
pub(crate) async fn goal_detail(
    State(state): State<Arc<AppState>>,
    Path((id, goal_id)): Path<(String, String)>,
) -> Response {
    let (store, root) = match scope_store(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let loaded = tokio::task::spawn_blocking(move || {
        let root = FsPath::new(&root);
        let goal = store.get_goal(root, &goal_id)?;
        let revisions = store.goal_revisions(root, &goal_id)?;
        let plans = store.plans_for_goal(root, &goal_id)?;
        Ok::<_, anyhow::Error>((goal, revisions, plans))
    })
    .await;
    match loaded {
        Ok(Ok((Some(goal), revisions, plans))) => Json(json!({
            "goal": goal,
            "revisions": revisions,
            "plans": plans,
        }))
        .into_response(),
        Ok(Ok((None, _, _))) => error_response(StatusCode::NOT_FOUND, "goal not found".to_owned()),
        Ok(Err(error)) => bad_request(format!("could not read goal: {error}")),
        Err(error) => blocking_error("goal task failed", error),
    }
}

/// PUT /api/scopes/{id}/goals/{goal_id} — user edit as a new approved revision.
pub(crate) async fn update_goal(
    State(state): State<Arc<AppState>>,
    Path((id, goal_id)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> Response {
    let (store, root) = match scope_store(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let loaded = tokio::task::spawn_blocking(move || {
        let root = FsPath::new(&root);
        let Some(existing) = store.get_goal(root, &goal_id)? else {
            return Ok::<_, anyhow::Error>(None);
        };
        let title = body
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or(&existing.title)
            .to_owned();
        let intent = body
            .get("intent")
            .and_then(Value::as_str)
            .unwrap_or(&existing.intent)
            .to_owned();
        let constraints = match body.get("constraints") {
            Some(value) => parse_constraint_value(Some(value)),
            None => existing.constraints.clone(),
        };
        let note = body.get("note").and_then(Value::as_str).unwrap_or("");
        let updated =
            store.update_goal(root, &goal_id, &title, &intent, constraints, "user", note)?;
        Ok(Some(updated))
    })
    .await;
    match loaded {
        Ok(Ok(Some(Some(goal)))) => Json(goal).into_response(),
        Ok(Ok(_)) => error_response(StatusCode::NOT_FOUND, "goal not found".to_owned()),
        Ok(Err(error)) => bad_request(format!("could not update goal: {error}")),
        Err(error) => blocking_error("goal task failed", error),
    }
}

/// DELETE /api/scopes/{id}/goals/{goal_id}
pub(crate) async fn delete_goal(
    State(state): State<Arc<AppState>>,
    Path((id, goal_id)): Path<(String, String)>,
) -> Response {
    let (store, root) = match scope_store(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let removed =
        tokio::task::spawn_blocking(move || store.delete_goal(FsPath::new(&root), &goal_id)).await;
    match removed {
        Ok(Ok(true)) => Json(json!({ "ok": true, "deleted": true })).into_response(),
        Ok(Ok(false)) => error_response(StatusCode::NOT_FOUND, "goal not found".to_owned()),
        Ok(Err(error)) => bad_request(format!("could not delete goal: {error}")),
        Err(error) => blocking_error("goal task failed", error),
    }
}

/// POST /api/scopes/{id}/goals/{goal_id}/revisions/{revision}/approve
pub(crate) async fn approve_goal(
    State(state): State<Arc<AppState>>,
    Path((id, goal_id, revision)): Path<(String, String, i64)>,
) -> Response {
    let (store, root) = match scope_store(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let approved = tokio::task::spawn_blocking(move || {
        store.approve_goal_edit(FsPath::new(&root), &goal_id, revision)
    })
    .await;
    match approved {
        Ok(Ok(Some(goal))) => Json(goal).into_response(),
        Ok(Ok(None)) => error_response(
            StatusCode::NOT_FOUND,
            "proposed goal revision not found".to_owned(),
        ),
        Ok(Err(error)) => bad_request(format!("could not approve goal edit: {error}")),
        Err(error) => blocking_error("goal task failed", error),
    }
}

/// POST /api/scopes/{id}/goals/{goal_id}/revisions/{revision}/reject
pub(crate) async fn reject_goal(
    State(state): State<Arc<AppState>>,
    Path((id, goal_id, revision)): Path<(String, String, i64)>,
) -> Response {
    let (store, root) = match scope_store(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let rejected = tokio::task::spawn_blocking(move || {
        store.reject_goal_edit(FsPath::new(&root), &goal_id, revision)
    })
    .await;
    match rejected {
        Ok(Ok(Some(revision))) => Json(revision).into_response(),
        Ok(Ok(None)) => error_response(
            StatusCode::NOT_FOUND,
            "proposed goal revision not found".to_owned(),
        ),
        Ok(Err(error)) => bad_request(format!("could not reject goal edit: {error}")),
        Err(error) => blocking_error("goal task failed", error),
    }
}

/// GET /api/scopes/{id}/concepts
pub(crate) async fn list_concepts(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    let (store, root) = match scope_store(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let loaded = tokio::task::spawn_blocking(move || {
        let root = FsPath::new(&root);
        let concepts = store.list_concepts(root)?;
        let state = store.goal_state(root)?;
        Ok::<_, anyhow::Error>((concepts, state))
    })
    .await;
    match loaded {
        Ok(Ok((concepts, state))) => Json(json!({
            "concepts": concepts,
            "activeConceptId": state.active_concept_id,
        }))
        .into_response(),
        Ok(Err(error)) => bad_request(format!("could not list concepts: {error}")),
        Err(error) => blocking_error("concept task failed", error),
    }
}

/// POST /api/scopes/{id}/concepts
pub(crate) async fn create_concept(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> Response {
    let (store, root) = match scope_store(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let name = body
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let description = body
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let instructions = body
        .get("instructions")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let created = tokio::task::spawn_blocking(move || {
        store.create_concept(FsPath::new(&root), &name, &description, &instructions)
    })
    .await;
    match created {
        Ok(Ok(concept)) => Json(concept).into_response(),
        Ok(Err(error)) => bad_request(format!("could not create concept: {error}")),
        Err(error) => blocking_error("concept task failed", error),
    }
}

/// PUT /api/scopes/{id}/concepts/{concept_id}
pub(crate) async fn update_concept(
    State(state): State<Arc<AppState>>,
    Path((id, concept_id)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> Response {
    let (store, root) = match scope_store(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let name = body
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let description = body
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let instructions = body
        .get("instructions")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let updated = tokio::task::spawn_blocking(move || {
        store.update_concept(
            FsPath::new(&root),
            &concept_id,
            &name,
            &description,
            &instructions,
        )
    })
    .await;
    match updated {
        Ok(Ok(Some(concept))) => Json(concept).into_response(),
        Ok(Ok(None)) => error_response(StatusCode::NOT_FOUND, "concept not found".to_owned()),
        Ok(Err(error)) => bad_request(format!("could not update concept: {error}")),
        Err(error) => blocking_error("concept task failed", error),
    }
}

/// DELETE /api/scopes/{id}/concepts/{concept_id}
pub(crate) async fn delete_concept(
    State(state): State<Arc<AppState>>,
    Path((id, concept_id)): Path<(String, String)>,
) -> Response {
    let (store, root) = match scope_store(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let concept_for_reply = concept_id.clone();
    let deleted =
        tokio::task::spawn_blocking(move || store.delete_concept(FsPath::new(&root), &concept_id))
            .await;
    match deleted {
        Ok(Ok(true)) => Json(json!({ "ok": true, "deleted": concept_for_reply })).into_response(),
        Ok(Ok(false)) => error_response(StatusCode::NOT_FOUND, "concept not found".to_owned()),
        Ok(Err(error)) => bad_request(format!("could not delete concept: {error}")),
        Err(error) => blocking_error("concept task failed", error),
    }
}

/// GET /api/scopes/{id}/plans?goalId=
pub(crate) async fn list_plans(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let (store, root) = match scope_store(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let goal_id = params
        .get("goalId")
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let loaded = tokio::task::spawn_blocking(move || {
        let root = FsPath::new(&root);
        match goal_id {
            Some(goal_id) => store.plans_for_goal(root, &goal_id),
            None => store.list_plans(root),
        }
    })
    .await;
    match loaded {
        Ok(Ok(plans)) => Json(json!({ "plans": plans })).into_response(),
        Ok(Err(error)) => bad_request(format!("could not list plans: {error}")),
        Err(error) => blocking_error("plan task failed", error),
    }
}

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

/// PUT /api/scopes/{id}/goal-state — select active goal/concept.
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
    let active_concept: Option<String> = match body.get("activeConceptId") {
        None => None,
        Some(Value::Null) => Some(String::new()),
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => return bad_request("activeConceptId must be a string"),
    };
    let updated = tokio::task::spawn_blocking(move || {
        store.set_goal_state(
            FsPath::new(&root),
            active_goal.as_deref(),
            active_concept.as_deref(),
        )
    })
    .await;
    match updated {
        Ok(Ok(state)) => Json(state).into_response(),
        Ok(Err(error)) => bad_request(format!("could not update goal state: {error}")),
        Err(error) => blocking_error("goal task failed", error),
    }
}
