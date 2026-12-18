//! HTTP routes for user-owned annotations (schema 22).
//!
//! Annotations are created, dismissed, reopened and resolved by explicit user
//! routes; agent replies go through the annotation agent tools and may only add
//! `planned` proposals. Route resolution is browser/API approval, never agent
//! tool execution.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use fnscope_model::{Annotation, ContextRef};
use fnscope_store::Store;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path as FsPath;
use std::sync::Arc;

use crate::{error_response, schema_scope, AppState};

fn bad_request(error: impl std::fmt::Display) -> Response {
    error_response(StatusCode::BAD_REQUEST, error.to_string())
}

fn blocking_error(label: &str, error: impl std::fmt::Display) -> Response {
    error_response(
        StatusCode::INTERNAL_SERVER_ERROR,
        format!("{label}: {error}"),
    )
}

fn parse_annotation(body: &Value) -> std::result::Result<Annotation, String> {
    serde_json::from_value::<Annotation>(body.clone())
        .map_err(|error| format!("invalid annotation: {error}"))
}

/// GET /api/scopes/{id}/annotations?status=active|open|stale|resolved|dismissed|all
pub(crate) async fn list_annotations(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let filter = query.get("status").cloned();
    let loaded = tokio::task::spawn_blocking(move || {
        let annotations = store.list_annotations(FsPath::new(&root), filter.as_deref())?;
        let counts = store.annotation_counts(FsPath::new(&root))?;
        Ok::<_, anyhow::Error>((annotations, counts))
    })
    .await;
    match loaded {
        Ok(Ok((annotations, counts))) => {
            Json(json!({ "annotations": annotations, "counts": counts })).into_response()
        }
        Ok(Err(error)) => bad_request(format!("could not list annotations: {error}")),
        Err(error) => blocking_error("annotation task failed", error),
    }
}

/// POST /api/scopes/{id}/annotations
pub(crate) async fn create_annotation(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let input = match parse_annotation(&body) {
        Ok(input) => input,
        Err(message) => return bad_request(message),
    };
    let created =
        tokio::task::spawn_blocking(move || store.create_annotation(FsPath::new(&root), &input))
            .await;
    match created {
        Ok(Ok(annotation)) => Json(annotation).into_response(),
        Ok(Err(error)) => bad_request(format!("could not create annotation: {error}")),
        Err(error) => blocking_error("annotation task failed", error),
    }
}

/// GET /api/scopes/{id}/annotations/{annotation_id}
pub(crate) async fn annotation_detail(
    State(state): State<Arc<AppState>>,
    Path((id, annotation_id)): Path<(String, String)>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let lookup = annotation_id.clone();
    let loaded =
        tokio::task::spawn_blocking(move || store.annotation_detail(FsPath::new(&root), &lookup))
            .await;
    match loaded {
        Ok(Ok(Some(detail))) => {
            Json(json!({ "annotation": detail.annotation, "replies": detail.replies }))
                .into_response()
        }
        Ok(Ok(None)) => error_response(
            StatusCode::NOT_FOUND,
            format!("unknown annotation: {annotation_id}"),
        ),
        Ok(Err(error)) => bad_request(format!("could not read annotation: {error}")),
        Err(error) => blocking_error("annotation task failed", error),
    }
}

/// PUT /api/scopes/{id}/annotations/{annotation_id}
pub(crate) async fn update_annotation(
    State(state): State<Arc<AppState>>,
    Path((id, annotation_id)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let title = body.get("title").and_then(Value::as_str).map(str::to_owned);
    let body_text = body.get("body").and_then(Value::as_str).map(str::to_owned);
    let lookup = annotation_id.clone();
    let updated = tokio::task::spawn_blocking(move || {
        let Some(existing) = store.get_annotation(FsPath::new(&root), &lookup)? else {
            return Ok::<_, anyhow::Error>(None);
        };
        let title = title.unwrap_or(existing.title);
        let body_text = body_text.unwrap_or(existing.body);
        store.update_annotation(FsPath::new(&root), &lookup, &title, &body_text)
    })
    .await;
    match updated {
        Ok(Ok(Some(annotation))) => Json(annotation).into_response(),
        Ok(Ok(None)) => error_response(
            StatusCode::NOT_FOUND,
            format!("unknown annotation: {annotation_id}"),
        ),
        Ok(Err(error)) => bad_request(format!("could not update annotation: {error}")),
        Err(error) => blocking_error("annotation task failed", error),
    }
}

/// POST /api/scopes/{id}/annotations/{annotation_id}/reply (user note only)
pub(crate) async fn reply_annotation(
    State(state): State<Arc<AppState>>,
    Path((id, annotation_id)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let text = body
        .get("body")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_owned();
    let change_id = body
        .get("changeId")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let reply = tokio::task::spawn_blocking(move || {
        store.add_annotation_reply(
            FsPath::new(&root),
            &annotation_id,
            "user",
            &text,
            "note",
            change_id.as_deref(),
        )
    })
    .await;
    match reply {
        Ok(Ok(reply)) => Json(reply).into_response(),
        Ok(Err(error)) => bad_request(format!("could not reply to annotation: {error}")),
        Err(error) => blocking_error("annotation task failed", error),
    }
}

async fn set_status(
    state: Arc<AppState>,
    id: String,
    annotation_id: String,
    status: &'static str,
    resolved_by: Option<&'static str>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let lookup = annotation_id.clone();
    let updated = tokio::task::spawn_blocking(move || {
        store.set_annotation_status(FsPath::new(&root), &lookup, status, resolved_by)
    })
    .await;
    match updated {
        Ok(Ok(Some(annotation))) => Json(annotation).into_response(),
        Ok(Ok(None)) => error_response(
            StatusCode::NOT_FOUND,
            format!("unknown annotation: {annotation_id}"),
        ),
        Ok(Err(error)) => bad_request(format!("could not update annotation: {error}")),
        Err(error) => blocking_error("annotation task failed", error),
    }
}

/// POST /api/scopes/{id}/annotations/{annotation_id}/resolve (explicit user click)
pub(crate) async fn resolve_annotation(
    State(state): State<Arc<AppState>>,
    Path((id, annotation_id)): Path<(String, String)>,
) -> Response {
    set_status(state, id, annotation_id, "resolved", Some("user")).await
}

/// POST /api/scopes/{id}/annotations/{annotation_id}/dismiss
pub(crate) async fn dismiss_annotation(
    State(state): State<Arc<AppState>>,
    Path((id, annotation_id)): Path<(String, String)>,
) -> Response {
    set_status(state, id, annotation_id, "dismissed", None).await
}

/// POST /api/scopes/{id}/annotations/{annotation_id}/reopen
pub(crate) async fn reopen_annotation(
    State(state): State<Arc<AppState>>,
    Path((id, annotation_id)): Path<(String, String)>,
) -> Response {
    set_status(state, id, annotation_id, "open", None).await
}

/// POST /api/scopes/{id}/annotations/{annotation_id}/in-progress
///
/// Explicit user/UI signal that the annotation was sent to the assistant and is
/// being worked on; the server also stamps this automatically when an assistant
/// turn is accepted with annotation context.
pub(crate) async fn in_progress_annotation(
    State(state): State<Arc<AppState>>,
    Path((id, annotation_id)): Path<(String, String)>,
) -> Response {
    set_status(state, id, annotation_id, "in_progress", None).await
}

/// Marks annotation targets referenced by a sent assistant turn as in progress.
///
/// Only items still `open` or `stale` move; resolved/dismissed history is never
/// overwritten and an id `all` marks every active open/stale annotation.
pub(crate) fn mark_sent_in_progress(store: &Store, root: &FsPath, refs: &[ContextRef]) {
    let mut ids: Vec<String> = Vec::new();
    for reference in refs {
        if !reference.kind.trim().eq_ignore_ascii_case("annotation") {
            continue;
        }
        let id = reference.id.trim();
        if id.is_empty() {
            continue;
        }
        if id.eq_ignore_ascii_case("all") {
            if let Ok(active) = store.list_annotations(root, Some("active")) {
                for annotation in active {
                    if annotation.status == "open" || annotation.status == "stale" {
                        ids.push(annotation.id);
                    }
                }
            }
        } else {
            ids.push(id.to_owned());
        }
    }
    ids.sort();
    ids.dedup();
    for id in ids {
        let Ok(Some(annotation)) = store.get_annotation(root, &id) else {
            continue;
        };
        if annotation.status == "open" || annotation.status == "stale" {
            let _ = store.set_annotation_status(root, &id, "in_progress", None);
        }
    }
}
