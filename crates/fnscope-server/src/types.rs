//! HTTP routes for project-owned type/model definitions (schema 21).
//!
//! Type definitions live separately from Blueprint schemas and cross-link by
//! normalized name; every handler resolves through the same scope store as
//! schemas and drafts.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use fnscope_model::TypeDefinition;
use serde_json::{json, Value};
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

fn parse_type(body: &Value) -> std::result::Result<TypeDefinition, String> {
    serde_json::from_value::<TypeDefinition>(body.clone())
        .map_err(|error| format!("invalid type definition: {error}"))
}

/// GET /api/scopes/{id}/types
pub(crate) async fn list_types(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let loaded = tokio::task::spawn_blocking(move || store.list_types(FsPath::new(&root))).await;
    match loaded {
        Ok(Ok(types)) => Json(json!({ "types": types })).into_response(),
        Ok(Err(error)) => bad_request(format!("could not list types: {error}")),
        Err(error) => blocking_error("type task failed", error),
    }
}

/// POST /api/scopes/{id}/types
pub(crate) async fn create_type(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let input = match parse_type(&body) {
        Ok(input) => input,
        Err(message) => return bad_request(message),
    };
    let created =
        tokio::task::spawn_blocking(move || store.create_type(FsPath::new(&root), &input)).await;
    match created {
        Ok(Ok(definition)) => Json(definition).into_response(),
        Ok(Err(error)) => bad_request(format!("could not create type: {error}")),
        Err(error) => blocking_error("type task failed", error),
    }
}

/// GET /api/scopes/{id}/types/{type_id}
pub(crate) async fn type_detail(
    State(state): State<Arc<AppState>>,
    Path((id, type_id)): Path<(String, String)>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let lookup = type_id.clone();
    let loaded =
        tokio::task::spawn_blocking(move || store.get_type(FsPath::new(&root), &lookup)).await;
    match loaded {
        Ok(Ok(Some(definition))) => Json(definition).into_response(),
        Ok(Ok(None)) => error_response(StatusCode::NOT_FOUND, format!("unknown type: {type_id}")),
        Ok(Err(error)) => bad_request(format!("could not read type: {error}")),
        Err(error) => blocking_error("type task failed", error),
    }
}

/// PUT /api/scopes/{id}/types/{type_id}
pub(crate) async fn update_type(
    State(state): State<Arc<AppState>>,
    Path((id, type_id)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let input = match parse_type(&body) {
        Ok(input) => input,
        Err(message) => return bad_request(message),
    };
    let lookup = type_id.clone();
    let updated =
        tokio::task::spawn_blocking(move || store.update_type(FsPath::new(&root), &lookup, &input))
            .await;
    match updated {
        Ok(Ok(Some(definition))) => Json(definition).into_response(),
        Ok(Ok(None)) => error_response(StatusCode::NOT_FOUND, format!("unknown type: {type_id}")),
        Ok(Err(error)) => bad_request(format!("could not update type: {error}")),
        Err(error) => blocking_error("type task failed", error),
    }
}

/// DELETE /api/scopes/{id}/types/{type_id}
pub(crate) async fn delete_type(
    State(state): State<Arc<AppState>>,
    Path((id, type_id)): Path<(String, String)>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let deleted =
        tokio::task::spawn_blocking(move || store.delete_type(FsPath::new(&root), &type_id)).await;
    match deleted {
        Ok(Ok(deleted)) => Json(json!({ "ok": true, "deleted": deleted })).into_response(),
        Ok(Err(error)) => bad_request(format!("could not delete type: {error}")),
        Err(error) => blocking_error("type task failed", error),
    }
}
