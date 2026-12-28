use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use crate::*;
use axum::body::{Body, Bytes};
use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, Path as AxumPath, Query, Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use base64::Engine as _;
use fnscope_model::{
    DraftFnRecord, FnGraph, FnRecord, InvokeRequest, InvokeResponse, ProjectBlueprint,
    SchemaRecord, TraceEntry,
};
use fnscope_store::{
    CreateDraftOutcome, CreateSchemaOutcome, DeleteDraftOutcome, DeleteSchemaOutcome,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio_stream::wrappers::errors::BroadcastStreamRecvError;
use tokio_stream::wrappers::{BroadcastStream, ReceiverStream};
use tokio_stream::StreamExt as _;

/// Query for the change ledger feed.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProjectChangesQuery {
    /// Only rows not yet marked reviewed.
    #[serde(default)]
    pub(crate) unreviewed: bool,
    /// Newest events to return; clamped by the store.
    #[serde(default)]
    pub(crate) limit: Option<usize>,
}

/// One change event as the browser consumes it.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ChangeEventView {
    pub(crate) id: String,
    pub(crate) project_id: String,
    pub(crate) revision: i64,
    pub(crate) source: String,
    pub(crate) changed_paths: Vec<String>,
    pub(crate) added_count: i64,
    pub(crate) modified_count: i64,
    pub(crate) removed_count: i64,
    pub(crate) moved_count: i64,
    pub(crate) formatted_count: i64,
    pub(crate) created_at: String,
}

/// One changed function as the browser consumes it.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FunctionChangeView {
    pub(crate) id: String,
    pub(crate) event_id: String,
    pub(crate) revision: i64,
    pub(crate) function_id: String,
    pub(crate) function_name: String,
    pub(crate) file_path: String,
    pub(crate) change_kind: String,
    pub(crate) added_lines: i64,
    pub(crate) removed_lines: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) diff_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) prev_ast_hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) next_ast_hash: Option<String>,
    pub(crate) changed_step_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) reviewed_at: Option<String>,
    pub(crate) created_at: String,
}

/// Parses a stored JSON string array, treating malformed data as empty.
pub(crate) fn stored_string_list(raw: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(raw).unwrap_or_default()
}

/// The inserted step ids stored by the store's step LCS.
pub(crate) fn stored_added_steps(raw: Option<&str>) -> Vec<String> {
    raw.and_then(|json| serde_json::from_str::<Value>(json).ok())
        .and_then(|value| value.get("added").cloned())
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default()
}

/// GET /api/scopes/{id}/changes - recent or unreviewed ledger rows.
pub(crate) async fn scoped_project_changes(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<ProjectChangesQuery>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return unknown_scope(&id);
    };
    let Some(root) = scope.project_root.clone() else {
        return Json(json!({ "events": [], "changes": [] })).into_response();
    };
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let loaded = tokio::task::spawn_blocking(move || {
        store.list_project_changes(Path::new(&root), query.unreviewed, limit)
    })
    .await;
    match loaded {
        Ok(Ok((events, changes))) => {
            let events: Vec<ChangeEventView> = events
                .into_iter()
                .map(|event| ChangeEventView {
                    id: event.id,
                    project_id: event.project_id,
                    revision: event.revision,
                    source: event.source,
                    changed_paths: stored_string_list(&event.changed_paths_json),
                    added_count: event.added_count,
                    modified_count: event.modified_count,
                    removed_count: event.removed_count,
                    moved_count: event.moved_count,
                    formatted_count: event.formatted_count,
                    created_at: event.created_at,
                })
                .collect();
            let changes: Vec<FunctionChangeView> = changes
                .into_iter()
                .map(|change| FunctionChangeView {
                    id: change.id,
                    event_id: change.event_id,
                    revision: change.revision,
                    function_id: change.function_id,
                    function_name: change.function_name,
                    file_path: change.file_path,
                    change_kind: change.change_kind,
                    added_lines: change.added_lines,
                    removed_lines: change.removed_lines,
                    diff_text: change.diff_text,
                    prev_ast_hash: change.prev_ast_hash,
                    next_ast_hash: change.next_ast_hash,
                    changed_step_ids: stored_added_steps(change.changed_step_ids_json.as_deref()),
                    reviewed_at: change.reviewed_at,
                    created_at: change.created_at,
                })
                .collect();
            Json(json!({ "events": events, "changes": changes })).into_response()
        }
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not read the change ledger: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("change ledger task failed: {error}"),
        ),
    }
}

/// Body of the review route.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReviewChangesRequest {
    /// Specific function ids to mark reviewed.
    #[serde(default)]
    pub(crate) function_ids: Vec<String>,
    /// Marks every unreviewed change of the project.
    #[serde(default)]
    pub(crate) all: bool,
}

/// POST /api/scopes/{id}/changes/review - acknowledge ledger rows.
pub(crate) async fn scoped_review_changes(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<ReviewChangesRequest>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return unknown_scope(&id);
    };
    if !body.all && body.function_ids.is_empty() {
        return error_response(
            StatusCode::BAD_REQUEST,
            "functionIds or all is required".to_owned(),
        );
    }
    let Some(root) = scope.project_root.clone() else {
        return Json(json!({ "reviewed": 0 })).into_response();
    };
    let targets = if body.all {
        None
    } else {
        Some(body.function_ids)
    };
    let reviewed = tokio::task::spawn_blocking(move || {
        store.mark_project_changes_reviewed(Path::new(&root), targets.as_deref())
    })
    .await;
    match reviewed {
        Ok(Ok(count)) => Json(json!({ "reviewed": count })).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not review the changes: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("review task failed: {error}"),
        ),
    }
}

/// Query for the project-wide open findings route.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FindingsQuery {
    /// Optional watcher id filter; `watcher` is accepted as a short alias.
    #[serde(default, alias = "watcher")]
    pub(crate) watcher_id: Option<String>,
}

/// GET /api/scopes/{id}/findings - unresolved watcher findings for one project.
pub(crate) async fn scoped_findings(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<FindingsQuery>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return Json(json!({ "findings": [] })).into_response();
    };
    let project_scope = scope.id.clone();
    let watcher_id = query
        .watcher_id
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let listed = tokio::task::spawn_blocking(move || {
        store.list_open_findings(&project_scope, watcher_id.as_deref())
    })
    .await;
    match listed {
        Ok(Ok(rows)) => {
            let findings: Vec<Value> = rows
                .into_iter()
                .map(|finding| {
                    json!({
                        "watcherId": finding.watcher_id,
                        "key": finding.finding_key,
                        "severity": finding.severity,
                        "title": finding.title,
                        "detail": finding.detail,
                        "createdAt": finding.created_at,
                    })
                })
                .collect();
            Json(json!({ "findings": findings })).into_response()
        }
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not list findings: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("findings task failed: {error}"),
        ),
    }
}
