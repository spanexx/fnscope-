//! Duplicate-aware watcher claim board route.

use crate::*;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;
use std::sync::Arc;

/// GET /api/scopes/{id}/watcher-board - active and recent watcher claims.
pub(crate) async fn scoped_watcher_board(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return Json(json!({ "claims": [] })).into_response();
    };
    let project_scope = scope.id.clone();
    let listed =
        tokio::task::spawn_blocking(move || store.list_watcher_claims(&project_scope, 80)).await;
    match listed {
        Ok(Ok(claims)) => {
            let active = claims
                .iter()
                .filter(|claim| {
                    matches!(
                        claim.status.as_str(),
                        "proposed" | "scheduled" | "dispatching" | "running"
                    )
                })
                .count();
            Json(json!({ "claims": claims, "activeCount": active })).into_response()
        }
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not read watcher claims: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("watcher board task failed: {error}"),
        ),
    }
}
