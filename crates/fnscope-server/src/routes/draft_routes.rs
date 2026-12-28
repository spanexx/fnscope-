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

/// Reads every draft id for edge target validation before a write.
pub(crate) async fn known_draft_ids(
    store: Arc<fnscope_store::Store>,
    root: String,
) -> std::result::Result<Vec<String>, Response> {
    match tokio::task::spawn_blocking(move || store.list_drafts(Path::new(&root))).await {
        Ok(Ok(drafts)) => Ok(drafts.into_iter().map(|draft| draft.id).collect()),
        Ok(Err(error)) => Err(error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not read drafts: {error}"),
        )),
        Err(error) => Err(error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("draft task failed: {error}"),
        )),
    }
}

/// Rejects a draft edge that names an unknown schema or peer draft before the write.
pub(crate) fn validate_draft_targets(
    draft: &DraftFnRecord,
    known_schemas: &[String],
    known_drafts: &[String],
) -> Result<(), String> {
    for edge in &draft.edges {
        match edge.target_kind.as_str() {
            "schema" => {
                if !known_schemas.iter().any(|id| id == &edge.target_id) {
                    return Err(format!(
                        "edge {:?} targets unknown schema {:?}",
                        edge.id, edge.target_id
                    ));
                }
            }
            "draft" => {
                if !known_drafts.iter().any(|id| id == &edge.target_id) {
                    return Err(format!(
                        "edge {:?} targets unknown draft {:?}",
                        edge.id, edge.target_id
                    ));
                }
            }
            other => {
                return Err(format!(
                    "edge {:?} has invalid targetKind {:?}",
                    edge.id, other
                ))
            }
        }
    }
    Ok(())
}

/// Lists every draft in one store-backed scope, in creation order.
pub(crate) async fn scoped_drafts(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let listed = tokio::task::spawn_blocking(move || store.list_drafts(Path::new(&root))).await;
    match listed {
        Ok(Ok(drafts)) => Json(json!({ "drafts": drafts })).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not list drafts: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("draft task failed: {error}"),
        ),
    }
}

/// Creates one draft, assigning missing ids and rejecting an unknown schema target.
pub(crate) async fn create_scoped_draft(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(mut draft): Json<DraftFnRecord>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    draft = draft.normalized();
    draft.ensure_ids();
    if let Err(message) = draft.validate() {
        return error_response(StatusCode::BAD_REQUEST, message);
    }
    let known_schemas = match known_schema_ids(Arc::clone(&store), root.clone()).await {
        Ok(known) => known,
        Err(response) => return response,
    };
    let known_drafts = match known_draft_ids(Arc::clone(&store), root.clone()).await {
        Ok(known) => known,
        Err(response) => return response,
    };
    if let Err(message) = validate_draft_targets(&draft, &known_schemas, &known_drafts) {
        return error_response(StatusCode::BAD_REQUEST, message);
    }
    let write = draft;
    let created =
        tokio::task::spawn_blocking(move || store.create_draft(Path::new(&root), &write)).await;
    match created {
        Ok(Ok(CreateDraftOutcome::Created(draft))) => {
            if let Some(response) = refresh_after_schema_write(&state) {
                return response;
            }
            (StatusCode::CREATED, Json(json!({ "draft": draft }))).into_response()
        }
        Ok(Ok(CreateDraftOutcome::Duplicate)) => {
            error_response(StatusCode::CONFLICT, "draft id already exists".to_owned())
        }
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not create draft: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("draft task failed: {error}"),
        ),
    }
}

/// Replaces one draft's inputs, steps and edges while keeping its id and position.
pub(crate) async fn update_scoped_draft(
    State(state): State<Arc<AppState>>,
    AxumPath((id, fn_id)): AxumPath<(String, String)>,
    Json(mut draft): Json<DraftFnRecord>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !draft.id.trim().is_empty() && draft.id.trim() != fn_id {
        return error_response(
            StatusCode::BAD_REQUEST,
            "draft id in the body must match the path".to_owned(),
        );
    }
    draft.id = fn_id.clone();
    draft = draft.normalized();
    draft.ensure_ids();
    if let Err(message) = draft.validate() {
        return error_response(StatusCode::BAD_REQUEST, message);
    }

    let lookup_store = Arc::clone(&store);
    let lookup_root = root.clone();
    let lookup_id = fn_id.clone();
    let existing =
        tokio::task::spawn_blocking(move || store.get_draft(Path::new(&lookup_root), &lookup_id))
            .await;
    match existing {
        Ok(Ok(Some(_))) => {}
        Ok(Ok(None)) => return error_response(StatusCode::NOT_FOUND, "draft not found".to_owned()),
        Ok(Err(error)) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("could not read draft: {error}"),
            )
        }
        Err(error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("draft task failed: {error}"),
            )
        }
    }

    let known_schemas = match known_schema_ids(Arc::clone(&lookup_store), root.clone()).await {
        Ok(known) => known,
        Err(response) => return response,
    };
    let known_drafts = match known_draft_ids(Arc::clone(&lookup_store), root.clone()).await {
        Ok(known) => known,
        Err(response) => return response,
    };
    if let Err(message) = validate_draft_targets(&draft, &known_schemas, &known_drafts) {
        return error_response(StatusCode::BAD_REQUEST, message);
    }
    let write = draft;
    let updated =
        tokio::task::spawn_blocking(move || lookup_store.upsert_draft(Path::new(&root), &write))
            .await;
    match updated {
        Ok(Ok(draft)) => {
            if let Some(response) = refresh_after_schema_write(&state) {
                return response;
            }
            Json(json!({ "draft": draft })).into_response()
        }
        Ok(Err(error)) => error_response(
            StatusCode::BAD_REQUEST,
            format!("could not update draft: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("draft task failed: {error}"),
        ),
    }
}

/// Deletes one draft and its child rows.
pub(crate) async fn delete_scoped_draft(
    State(state): State<Arc<AppState>>,
    AxumPath((id, fn_id)): AxumPath<(String, String)>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let removed =
        tokio::task::spawn_blocking(move || store.delete_draft(Path::new(&root), &fn_id)).await;
    match removed {
        Ok(Ok(DeleteDraftOutcome::Deleted(draft))) => {
            if let Some(response) = refresh_after_schema_write(&state) {
                return response;
            }
            Json(json!({ "ok": true, "deleted": draft.id })).into_response()
        }
        Ok(Ok(DeleteDraftOutcome::NotFound)) => {
            error_response(StatusCode::NOT_FOUND, "draft not found".to_owned())
        }
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not delete draft: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("draft task failed: {error}"),
        ),
    }
}
