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

/// Resolves a scope id to its store and canonical project root for schema routes.
pub(crate) fn schema_scope(
    state: &AppState,
    id: &str,
) -> std::result::Result<(Arc<fnscope_store::Store>, String), Response> {
    if !workspace::is_valid_scope_id(id) {
        return Err(unknown_scope(id));
    }
    let Some(scope) = state.registry.scope(id) else {
        return Err(unknown_scope(id));
    };
    let Some(root) = scope.project_root.clone() else {
        return Err(unknown_scope(id));
    };
    let Some(store) = state.registry.store() else {
        return Err(error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        ));
    };
    Ok((store, root))
}

/// Rejects a relation that names neither its own schema nor an existing one.
pub(crate) fn validate_schema_targets(
    schema: &SchemaRecord,
    known: &[String],
) -> Result<(), String> {
    for relation in &schema.relations {
        if relation.target_schema_id != schema.id && !known.contains(&relation.target_schema_id) {
            return Err(format!(
                "relation {:?} targets unknown schema {:?}",
                relation.id, relation.target_schema_id
            ));
        }
    }
    Ok(())
}

/// Reads every schema id for target validation before a write.
pub(crate) async fn known_schema_ids(
    store: Arc<fnscope_store::Store>,
    root: String,
) -> std::result::Result<Vec<String>, Response> {
    match tokio::task::spawn_blocking(move || store.list_schemas(Path::new(&root))).await {
        Ok(Ok(schemas)) => Ok(schemas.into_iter().map(|schema| schema.id).collect()),
        Ok(Err(error)) => Err(error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not read schemas: {error}"),
        )),
        Err(error) => Err(error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("schema task failed: {error}"),
        )),
    }
}

/// Refreshes the registry after a schema write; a failure becomes a 500 response.
pub(crate) fn refresh_after_schema_write(state: &AppState) -> Option<Response> {
    state
        .registry
        .refresh_from_store()
        .err()
        .map(|message| error_response(StatusCode::INTERNAL_SERVER_ERROR, message))
}

/// Lists the touchpoints inferred by the last scan for one scope.
pub(crate) async fn scoped_schema_links(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let listed = tokio::task::spawn_blocking(move || store.schema_links(Path::new(&root))).await;
    match listed {
        Ok(Ok(links)) => Json(json!({ "links": links })).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not list schema links: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("schema link task failed: {error}"),
        ),
    }
}

/// Query for `GET /api/scopes/{id}/breadcrumbs`.
#[derive(Deserialize)]
pub(crate) struct BreadcrumbQuery {
    pub(crate) symbol: String,
    #[serde(default)]
    pub(crate) file: Option<String>,
}

/// Returns the aggregated cross-scope trace for one symbol.
pub(crate) async fn scoped_breadcrumbs(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<BreadcrumbQuery>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let symbol = query.symbol.trim().to_owned();
    if symbol.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "symbol is required".to_owned());
    }
    let Some(store) = state.registry.store() else {
        return unknown_scope(&id);
    };
    if state.registry.scope(&id).is_none() {
        return unknown_scope(&id);
    }
    let file = query.file.filter(|value| !value.trim().is_empty());
    let loaded =
        tokio::task::spawn_blocking(move || store.symbol_breadcrumbs(&symbol, file.as_deref()))
            .await;
    match loaded {
        Ok(Ok(rows)) => {
            let trace = fnscope_model::SymbolTrace::from_rows(&query.symbol, rows);
            Json(json!({
                "ok": true,
                "symbol": trace.symbol,
                "definitions": trace.definitions,
                "exports": trace.exports,
                "callers": trace.callers,
                "external": trace.external,
                "indirect": trace.indirect,
                "untrusted": trace.untrusted,
            }))
            .into_response()
        }
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not read breadcrumbs: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("breadcrumb task failed: {error}"),
        ),
    }
}

/// Query for `GET /api/scopes/{id}/file`.
#[derive(Deserialize)]
pub(crate) struct FilePeekQuery {
    pub(crate) path: String,
    #[serde(default)]
    pub(crate) line: Option<usize>,
    #[serde(default)]
    pub(crate) root: Option<String>,
}

/// Reads one file from any registered root for the breadcrumb popover.
pub(crate) async fn scoped_file(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<FilePeekQuery>,
) -> Response {
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return unknown_scope(&id);
    };
    let path = query.path.trim().to_owned();
    if path.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "path is required".to_owned());
    }
    let tool = crate::agent::tools::filesystem::ReadFileTool::new(
        query
            .root
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| scope.scan_root.clone()),
    )
    .with_store(store);
    let call = fnscope_agent::ToolCall {
        id: "file-peek".to_owned(),
        name: "workspace.read_file".to_owned(),
        args: json!({ "path": path }),
    };
    let result = fnscope_agent::Tool::execute(&tool, &call);
    if !result.ok {
        return error_response(StatusCode::NOT_FOUND, result.summary);
    }
    Json(json!({
        "ok": true,
        "path": result.data["path"],
        "root": result.data["root"],
        "text": result.data["text"],
        "line": query.line.unwrap_or(1).max(1),
    }))
    .into_response()
}

/// Lists every schema in one store-backed scope.
pub(crate) async fn scoped_schemas(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let listed = tokio::task::spawn_blocking(move || store.list_schemas(Path::new(&root))).await;
    match listed {
        Ok(Ok(schemas)) => Json(json!({ "ok": true, "schemas": schemas })).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not list schemas: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("schema task failed: {error}"),
        ),
    }
}

/// Creates one schema, assigning missing ids and rejecting an unknown target.
pub(crate) async fn create_scoped_schema(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(mut schema): Json<SchemaRecord>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    schema = schema.normalized();
    schema.ensure_ids();
    if let Err(message) = schema.validate() {
        return error_response(StatusCode::BAD_REQUEST, message);
    }
    let known = match known_schema_ids(Arc::clone(&store), root.clone()).await {
        Ok(known) => known,
        Err(response) => return response,
    };
    if let Err(message) = validate_schema_targets(&schema, &known) {
        return error_response(StatusCode::BAD_REQUEST, message);
    }
    let write = schema;
    let created =
        tokio::task::spawn_blocking(move || store.create_schema(Path::new(&root), &write)).await;
    match created {
        Ok(Ok(CreateSchemaOutcome::Created(schema))) => {
            if let Some(response) = refresh_after_schema_write(&state) {
                return response;
            }
            Json(json!({ "ok": true, "schema": schema })).into_response()
        }
        Ok(Ok(CreateSchemaOutcome::Duplicate)) => {
            error_response(StatusCode::CONFLICT, "schema id already exists".to_owned())
        }
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not create schema: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("schema task failed: {error}"),
        ),
    }
}

/// Replaces one schema's fields and relations while keeping its id and position.
pub(crate) async fn update_scoped_schema(
    State(state): State<Arc<AppState>>,
    AxumPath((id, schema_id)): AxumPath<(String, String)>,
    Json(mut schema): Json<SchemaRecord>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !schema.id.trim().is_empty() && schema.id.trim() != schema_id {
        return error_response(
            StatusCode::BAD_REQUEST,
            "schema id in the body must match the path".to_owned(),
        );
    }
    schema.id = schema_id.clone();
    schema = schema.normalized();
    schema.ensure_ids();
    if let Err(message) = schema.validate() {
        return error_response(StatusCode::BAD_REQUEST, message);
    }

    let lookup_store = Arc::clone(&store);
    let lookup_root = root.clone();
    let lookup_id = schema_id.clone();
    let existing =
        tokio::task::spawn_blocking(move || store.get_schema(Path::new(&lookup_root), &lookup_id))
            .await;
    match existing {
        Ok(Ok(Some(_))) => {}
        Ok(Ok(None)) => {
            return error_response(StatusCode::NOT_FOUND, "schema not found".to_owned())
        }
        Ok(Err(error)) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("could not read schema: {error}"),
            )
        }
        Err(error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("schema task failed: {error}"),
            )
        }
    }

    let known = match known_schema_ids(Arc::clone(&lookup_store), root.clone()).await {
        Ok(known) => known,
        Err(response) => return response,
    };
    if let Err(message) = validate_schema_targets(&schema, &known) {
        return error_response(StatusCode::BAD_REQUEST, message);
    }
    let write = schema;
    let updated =
        tokio::task::spawn_blocking(move || lookup_store.upsert_schema(Path::new(&root), &write))
            .await;
    match updated {
        Ok(Ok(schema)) => {
            if let Some(response) = refresh_after_schema_write(&state) {
                return response;
            }
            Json(json!({ "ok": true, "schema": schema })).into_response()
        }
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not update schema: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("schema task failed: {error}"),
        ),
    }
}

/// Deletes one schema unless another schema still points at it.
pub(crate) async fn delete_scoped_schema(
    State(state): State<Arc<AppState>>,
    AxumPath((id, schema_id)): AxumPath<(String, String)>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let removed =
        tokio::task::spawn_blocking(move || store.delete_schema(Path::new(&root), &schema_id))
            .await;
    match removed {
        Ok(Ok(DeleteSchemaOutcome::Deleted(schema))) => {
            if let Some(response) = refresh_after_schema_write(&state) {
                return response;
            }
            Json(json!({ "ok": true, "deleted": schema.id })).into_response()
        }
        Ok(Ok(DeleteSchemaOutcome::NotFound)) => {
            error_response(StatusCode::NOT_FOUND, "schema not found".to_owned())
        }
        Ok(Ok(DeleteSchemaOutcome::Referenced { schemas, drafts })) => {
            let referrers: Vec<Value> = schemas
                .into_iter()
                .map(|referrer| {
                    json!({
                        "schemaId": referrer.schema_id,
                        "name": referrer.name,
                        "relationIds": referrer.relation_ids,
                    })
                })
                .collect();
            let draft_referrers: Vec<Value> = drafts
                .into_iter()
                .map(|referrer| {
                    json!({
                        "fnId": referrer.fn_id,
                        "name": referrer.name,
                        "edgeIds": referrer.edge_ids,
                    })
                })
                .collect();
            (
                StatusCode::CONFLICT,
                Json(json!({
                    "error": "schema is still referenced",
                    "referrers": referrers,
                    "draftReferrers": draft_referrers,
                })),
            )
                .into_response()
        }
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not delete schema: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("schema task failed: {error}"),
        ),
    }
}
