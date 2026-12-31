//! Continue route for a turn paused by the step-limit watcher.
//!
//! Signals exactly one pending wait slot; the paused controller thread resumes
//! the same transcript without starting a fresh ask. No waiter -> 404.

use std::sync::Arc;

use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

use crate::agent::step_guard::StepLimitRegistry;
use crate::{AppState, ScopeConfig};

/// Step-limit routes merged into the orchestrator kernel router.
pub(crate) fn router() -> Router<Arc<AppState>> {
    Router::new().route(
        "/api/scopes/{id}/assistant/step-limit/continue",
        post(continue_step_limit),
    )
}

/// Optional body lets the UI target one execution scope/turn precisely.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ContinueStepLimitBody {
    #[serde(default)]
    pub scope_id: Option<String>,
    #[serde(default)]
    pub turn_id: Option<String>,
}

/// POST /api/scopes/{id}/assistant/step-limit/continue - resume a paused turn.
pub(crate) async fn continue_step_limit(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    body: Option<Json<ContinueStepLimitBody>>,
) -> Response {
    let scope = match resolve_scope(&state, &id) {
        Ok(scope) => scope,
        Err(response) => return response,
    };
    let project_key =
        fnscope_store::canonical_root(&scope.scan_root).unwrap_or_else(|_| scope.id.clone());
    let session_id = state
        .registry
        .store()
        .and_then(|store| {
            store
                .get_or_create_assistant_session(&crate::session::session_scope_key(&scope))
                .ok()
        })
        .map(|session| session.id);
    let body = body.map(|Json(body)| body).unwrap_or_default();
    let signalled = StepLimitRegistry::global().signal_matching(
        &project_key,
        session_id.as_deref(),
        body.scope_id.as_deref(),
        body.turn_id.as_deref(),
    );
    match signalled {
        Some(wait) => Json(json!({
            "ok": true,
            "continued": true,
            "scopeId": wait.scope_id,
            "turnId": wait.turn_id,
        }))
        .into_response(),
        None => crate::assistant_error(
            StatusCode::NOT_FOUND,
            "no paused step-limit wait is active for this scope".to_owned(),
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
