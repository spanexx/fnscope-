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

/// Lists every configured scope with its availability and relative root.
pub(crate) async fn scopes(State(state): State<Arc<AppState>>) -> Json<workspace::ScopeList> {
    let configured = state.registry.scopes();
    let mut descriptors = Vec::with_capacity(configured.len());
    for scope in &configured {
        // A browser removal deletes the store row; hide the stale scope until restart.
        if scope
            .project_root
            .as_deref()
            .is_some_and(|root| !state.registry.project_exists(root))
        {
            continue;
        }
        descriptors.push(state.registry.descriptor(scope).await);
    }
    let default_scope = state.registry.default_scope();
    let default_scope = if descriptors.iter().any(|scope| scope.id == default_scope) {
        default_scope
    } else {
        descriptors
            .first()
            .map(|scope| scope.id.clone())
            .unwrap_or_else(|| state.registry.default_scope())
    };
    Json(workspace::ScopeList {
        scopes: descriptors,
        default_scope,
    })
}

/// Rebuilds the scope registry from the store after an out-of-process scan.
pub(crate) async fn refresh_workspace(State(state): State<Arc<AppState>>) -> Response {
    // Pick up projects scanned by another process first, then rescan manifests.
    let registered = match state.registry.refresh_from_store() {
        Ok(count) => count,
        Err(message) => return error_response(StatusCode::INTERNAL_SERVER_ERROR, message),
    };
    let coordinator = Arc::clone(&state.rescan);
    let refresh = tokio::task::spawn_blocking(move || coordinator.rescan_all("manual")).await;
    match refresh {
        Ok(Ok(count)) => {
            Json(json!({ "ok": true, "scopes": count.max(registered), "rescanned": true }))
                .into_response()
        }
        Ok(Err(message)) => error_response(StatusCode::INTERNAL_SERVER_ERROR, message),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("refresh task failed: {error}"),
        ),
    }
}

/// Request body for opening a local folder in the workspace.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OpenWorkspaceRequest {
    /// Absolute folder (or file whose parent folder is scanned).
    pub(crate) path: String,
}

/// Scans a chosen folder into the store, then makes it the newest registered scope.
pub(crate) async fn open_workspace(
    State(state): State<Arc<AppState>>,
    Json(request): Json<OpenWorkspaceRequest>,
) -> Response {
    let requested = request.path.trim().to_owned();
    if requested.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "path is required".to_owned());
    }
    let mut opened_file: Option<String> = None;
    let target = match PathBuf::from(&requested).canonicalize() {
        Ok(path) if path.is_dir() => path,
        Ok(path) if path.is_file() => {
            opened_file = path
                .file_name()
                .and_then(|name| name.to_str())
                .map(str::to_owned);
            match path.parent() {
                Some(parent) => parent.to_path_buf(),
                None => {
                    return error_response(
                        StatusCode::BAD_REQUEST,
                        "the file has no parent folder".to_owned(),
                    )
                }
            }
        }
        Ok(_) => {
            return error_response(
                StatusCode::BAD_REQUEST,
                "path is not a file or folder".to_owned(),
            )
        }
        Err(error) => {
            return error_response(
                StatusCode::BAD_REQUEST,
                format!("cannot resolve {requested}: {error}"),
            )
        }
    };
    let Some(store) = state.registry.store() else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    let scan_target = target.clone();
    let relink_store = Arc::clone(&store);
    let scanned = tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
        let options = fnscope_core::ScanOptions {
            target_dir: scan_target.clone(),
            ..Default::default()
        };
        let (graph, report) =
            fnscope_core::scan(&options, Path::new("."), chrono::Utc::now().to_rfc3339())?;
        let display_root = scan_target
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .unwrap_or(".")
            .to_owned();
        store.upsert_graph_from(&scan_target, &display_root, "", "", &graph, "manual")?;
        store.upsert_scanned_schemas(&scan_target, &report.schemas, &report.schema_links)?;
        Ok(())
    })
    .await;
    match scanned {
        Ok(Ok(())) => {}
        Ok(Err(error)) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("scan failed: {error}"),
            )
        }
        Err(error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("scan task failed: {error}"),
            )
        }
    }
    if let Err(message) = state.registry.refresh_from_store() {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, message);
    }
    let roots: Vec<symbols::RootScope> = state
        .registry
        .scopes()
        .into_iter()
        .filter_map(|scope| {
            scope
                .project_root
                .map(|root| (scope.id, PathBuf::from(root)))
        })
        .collect();
    match tokio::task::spawn_blocking(move || symbols::relink_roots(&roots, &relink_store)).await {
        Ok(Ok(_)) => {}
        Ok(Err(error)) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("breadcrumb linking failed: {error}"),
            )
        }
        Err(error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("breadcrumb task failed: {error}"),
            )
        }
    }
    let scope_id = fnscope_store::canonical_root(&target)
        .ok()
        .and_then(|root| {
            state
                .registry
                .scopes()
                .into_iter()
                .find(|scope| scope.project_root.as_deref() == Some(root.as_str()))
                .map(|scope| scope.id)
        });
    // The scan above was out-of-band, so seed the coordinator's baseline.
    if let Some(scope_id) = scope_id.as_deref() {
        let _ = state.rescan.note_scan(scope_id);
    }
    Json(json!({
        "ok": true,
        "scopeId": scope_id,
        "file": opened_file,
        "folderPath": target.to_string_lossy(),
    }))
    .into_response()
}

/// Request body for creating a project with its intended stack before any code exists.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateWorkspaceRequest {
    /// Folder to create: an existing directory or a missing leaf inside an existing parent.
    pub(crate) path: String,
    /// Optional human-readable project name; derived from the folder when blank.
    #[serde(default)]
    pub(crate) name: String,
    /// Optional intended implementation language; freeform blueprint metadata.
    #[serde(default)]
    pub(crate) language: String,
    /// Optional framework choice.
    #[serde(default)]
    pub(crate) framework: Option<String>,
    /// Optional database choice.
    #[serde(default)]
    pub(crate) database: Option<String>,
    /// Optional freeform notes.
    #[serde(default)]
    pub(crate) notes: Option<String>,
}

/// Query for resolving a project blueprint from a directory path.
#[derive(serde::Deserialize)]
pub(crate) struct WorkspaceBlueprintQuery {
    /// Directory whose canonical root is looked up in the store.
    pub(crate) path: String,
}

/// Rejects a value that cannot be a single safe directory component.
pub(crate) fn validate_single_component(value: &str, field: &str) -> Result<(), String> {
    if value.is_empty() {
        return Err(format!("{field} must not be empty"));
    }
    if value == "." || value == ".." {
        return Err(format!("{field} must be a single path component"));
    }
    if value.contains('/') || value.contains('\\') || value.contains('\0') {
        return Err(format!("{field} must be a single path component"));
    }
    Ok(())
}

/// Resolves a create target: an existing directory, or a missing leaf inside an existing parent.
pub(crate) fn resolve_create_target(requested: &str) -> Result<PathBuf, String> {
    let path = Path::new(requested);
    if path.exists() {
        let canonical = path
            .canonicalize()
            .map_err(|error| format!("cannot resolve {requested}: {error}"))?;
        if !canonical.is_dir() {
            return Err("path is not a directory".to_owned());
        }
        return Ok(canonical);
    }
    let leaf = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "path must end with a directory name".to_owned())?;
    validate_single_component(leaf, "path")?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let canonical_parent = parent
        .canonicalize()
        .map_err(|error| format!("cannot resolve parent of {requested}: {error}"))?;
    if !canonical_parent.is_dir() {
        return Err("the parent path is not a directory".to_owned());
    }
    Ok(canonical_parent.join(leaf))
}

/// Creates a project and its blueprint, then makes it the newest registered scope.
pub(crate) async fn create_workspace(
    State(state): State<Arc<AppState>>,
    Json(request): Json<CreateWorkspaceRequest>,
) -> Response {
    let requested = request.path.trim().to_owned();
    if requested.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "path is required".to_owned());
    }
    let target = match resolve_create_target(&requested) {
        Ok(target) => target,
        Err(message) => return error_response(StatusCode::BAD_REQUEST, message),
    };
    let derived_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::trim)
        .filter(|name| !name.is_empty() && *name != "." && *name != "..")
        .unwrap_or("project")
        .to_owned();
    let name = if request.name.trim().is_empty() {
        derived_name
    } else {
        request.name.trim().to_owned()
    };
    let blueprint = ProjectBlueprint {
        name,
        language: request.language,
        framework: request.framework,
        database: request.database,
        notes: request.notes,
    }
    .normalized();

    if let Err(message) = blueprint.validate() {
        return error_response(StatusCode::BAD_REQUEST, message);
    }
    if let Err(message) = validate_single_component(&blueprint.name, "name") {
        return error_response(StatusCode::BAD_REQUEST, message);
    }

    let Some(store) = state.registry.store() else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };

    let blueprint_for_store = blueprint.clone();
    let created =
        tokio::task::spawn_blocking(move || store.create_project(&target, &blueprint_for_store))
            .await;

    let summary = match created {
        Ok(Ok(summary)) => summary,
        Ok(Err(error)) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("could not create project: {error}"),
            )
        }
        Err(error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("create task failed: {error}"),
            )
        }
    };

    if let Err(message) = state.registry.refresh_from_store() {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, message);
    }

    let (folder_name, folder_root) = workspace::project_names(&summary);
    let scope_id = state
        .registry
        .scopes()
        .into_iter()
        .find(|scope| scope.project_root.as_deref() == Some(summary.root.as_str()))
        .map(|scope| scope.id)
        .unwrap_or_else(|| workspace::scope_id_for_root(&summary.root));
    Json(json!({
        "ok": true,
        "scopeId": scope_id,
        "project": blueprint,
        "folder": { "name": folder_name, "rootDir": folder_root },
    }))
    .into_response()
}

/// Reports every probeable runtime so the UI can badge availability without blocking.
pub(crate) async fn env_probe_handler() -> Json<Value> {
    let runtimes = tokio::task::spawn_blocking(env_probe::probe)
        .await
        .unwrap_or_default();
    Json(json!({ "ok": true, "runtimes": runtimes }))
}
