use std::io::Write;
use std::path::{Component, Path};
use std::sync::Arc;

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use fnscope_model::step_code_hash;
use serde::Deserialize;
use serde_json::json;

use super::file_paths::{validate_relative_path, FileError, SAVE_LOCK};
use super::file_routes::{scope_root, FileContentQuery};
use super::file_scan::{has_binary_extension, mtime_ms, MAX_EDITABLE_BYTES};
use crate::agent::tools::filesystem::contained;
use crate::{error_response, AppState};

/// Body for `POST /api/scopes/{id}/files`.
#[derive(Deserialize)]
pub(crate) struct CreateFileRequest {
    path: String,
    #[serde(default)]
    content: String,
}

/// Body for `POST /api/scopes/{id}/folders`.
#[derive(Deserialize)]
pub(crate) struct CreateFolderRequest {
    path: String,
}

/// Body for `PATCH /api/scopes/{id}/file`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RenameFileRequest {
    path: String,
    new_path: String,
}

/// Shared content guards so create rejects what save would reject.
fn validate_content(content: &str) -> Result<(), FileError> {
    if content.len() > MAX_EDITABLE_BYTES {
        return Err((
            StatusCode::PAYLOAD_TOO_LARGE,
            format!(
                "content is larger than {} MiB",
                MAX_EDITABLE_BYTES / (1024 * 1024)
            ),
        ));
    }
    if content.as_bytes().contains(&0) {
        return Err((
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "content cannot contain NUL bytes".to_owned(),
        ));
    }
    Ok(())
}

/// Creates missing parents while proving every existing component stays inside root.
fn ensure_parent(root: &Path, relative: &str) -> Result<(), FileError> {
    let canonical_root = root.canonicalize().map_err(|error| {
        (
            StatusCode::BAD_REQUEST,
            format!("workspace root is not readable: {error}"),
        )
    })?;
    let parent = Path::new(relative).parent().unwrap_or(Path::new(""));
    let mut current = canonical_root.clone();
    for component in parent.components() {
        let Component::Normal(name) = component else {
            return Err((
                StatusCode::BAD_REQUEST,
                "path must be a relative file inside the workspace".to_owned(),
            ));
        };
        current.push(name);
        if current.exists() {
            let canonical = current.canonicalize().map_err(|error| {
                (
                    StatusCode::BAD_REQUEST,
                    format!("parent directory is not readable: {error}"),
                )
            })?;
            if !canonical.starts_with(&canonical_root) {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "path is outside the workspace".to_owned(),
                ));
            }
            if !canonical.is_dir() {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!("parent path is not a directory: {relative}"),
                ));
            }
            current = canonical;
        } else {
            std::fs::create_dir(&current).map_err(|error| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("could not create parent directory for {relative}: {error}"),
                )
            })?;
            let canonical = current.canonicalize().map_err(|error| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("could not verify parent directory for {relative}: {error}"),
                )
            })?;
            if !canonical.starts_with(&canonical_root) {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "path is outside the workspace".to_owned(),
                ));
            }
            current = canonical;
        }
    }
    Ok(())
}

/// POST /api/scopes/{id}/files - create a new UTF-8 file without overwriting.
pub(crate) async fn create_scope_file(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(request): Json<CreateFileRequest>,
) -> Response {
    if let Err((status, message)) = validate_content(&request.content) {
        return error_response(status, message);
    }
    let (scope, root) = match scope_root(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let relative = match validate_relative_path(&request.path) {
        Ok(path) => path,
        Err((status, message)) => return error_response(status, message),
    };
    if has_binary_extension(Path::new(&relative)) {
        return error_response(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            format!("binary file cannot be edited: {relative}"),
        );
    }
    let Some(target) = contained(&root, &relative) else {
        return error_response(
            StatusCode::BAD_REQUEST,
            "path is outside the workspace".to_owned(),
        );
    };
    let response_path = relative.clone();
    let coordinator = Arc::clone(&state.rescan);
    let scope_id = scope.id.clone();
    let content = request.content;
    let created = tokio::task::spawn_blocking(move || -> Result<(u64, u64, String), FileError> {
        let _guard = SAVE_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if target.exists() {
            return Err((
                StatusCode::CONFLICT,
                format!("file already exists: {relative}"),
            ));
        }
        ensure_parent(&root, &relative)?;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::AlreadyExists {
                    (
                        StatusCode::CONFLICT,
                        format!("file already exists: {relative}"),
                    )
                } else {
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("could not create {relative}: {error}"),
                    )
                }
            })?;
        if let Err(error) = file.write_all(content.as_bytes()) {
            let _ = std::fs::remove_file(&target);
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("could not write {relative}: {error}"),
            ));
        }
        drop(file);
        let metadata = std::fs::metadata(&target).ok();
        coordinator
            .rescan_file(&scope_id, "editor", &relative)
            .map_err(|message| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("created file but rescan failed: {message}"),
                )
            })?;
        Ok((
            content.len() as u64,
            metadata.as_ref().map(mtime_ms).unwrap_or(0),
            step_code_hash(&content),
        ))
    })
    .await;
    match created {
        Ok(Ok((size, mtime_ms, hash))) => Json(json!({
            "ok": true,
            "path": response_path,
            "size": size,
            "mtimeMs": mtime_ms,
            "hash": hash,
        }))
        .into_response(),
        Ok(Err((status, message))) => error_response(status, message),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("file create task failed: {error}"),
        ),
    }
}

/// POST /api/scopes/{id}/folders - create a new directory without overwriting.
pub(crate) async fn create_scope_folder(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(request): Json<CreateFolderRequest>,
) -> Response {
    let (_scope, root) = match scope_root(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let relative = match validate_relative_path(&request.path) {
        Ok(path) => path,
        Err((status, message)) => return error_response(status, message),
    };
    let Some(target) = contained(&root, &relative) else {
        return error_response(
            StatusCode::BAD_REQUEST,
            "path is outside the workspace".to_owned(),
        );
    };
    let response_path = relative.clone();
    let created = tokio::task::spawn_blocking(move || -> Result<(), FileError> {
        let _guard = SAVE_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if target.exists() {
            return Err((
                StatusCode::CONFLICT,
                format!("folder already exists: {relative}"),
            ));
        }
        ensure_parent(&root, &relative)?;
        std::fs::create_dir(&target).map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                (
                    StatusCode::CONFLICT,
                    format!("folder already exists: {relative}"),
                )
            } else {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("could not create folder {relative}: {error}"),
                )
            }
        })
    })
    .await;
    match created {
        Ok(Ok(())) => Json(json!({ "ok": true, "path": response_path })).into_response(),
        Ok(Err((status, message))) => error_response(status, message),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("folder create task failed: {error}"),
        ),
    }
}

/// PATCH /api/scopes/{id}/file - rename or move one file inside the scope.
pub(crate) async fn rename_scope_file(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(request): Json<RenameFileRequest>,
) -> Response {
    let (scope, root) = match scope_root(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let relative = match validate_relative_path(&request.path) {
        Ok(path) => path,
        Err((status, message)) => return error_response(status, message),
    };
    let new_relative = match validate_relative_path(&request.new_path) {
        Ok(path) => path,
        Err((status, message)) => return error_response(status, message),
    };
    if relative == new_relative {
        return error_response(
            StatusCode::BAD_REQUEST,
            "source and destination are the same".to_owned(),
        );
    }
    if has_binary_extension(Path::new(&new_relative)) {
        return error_response(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            format!("binary file cannot be edited: {new_relative}"),
        );
    }
    let Some(source) = contained(&root, &relative) else {
        return error_response(
            StatusCode::BAD_REQUEST,
            "path is outside the workspace".to_owned(),
        );
    };
    let Some(target) = contained(&root, &new_relative) else {
        return error_response(
            StatusCode::BAD_REQUEST,
            "path is outside the workspace".to_owned(),
        );
    };
    let response_path = new_relative.clone();
    let previous_path = relative.clone();
    let coordinator = Arc::clone(&state.rescan);
    let scope_id = scope.id.clone();
    let renamed = tokio::task::spawn_blocking(move || -> Result<(u64, u64), FileError> {
        let _guard = SAVE_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let source_meta = std::fs::metadata(&source)
            .map_err(|_| (StatusCode::NOT_FOUND, format!("file not found: {relative}")))?;
        if !source_meta.is_file() {
            return Err((StatusCode::BAD_REQUEST, format!("not a file: {relative}")));
        }
        if target.exists() {
            return Err((
                StatusCode::CONFLICT,
                format!("target already exists: {new_relative}"),
            ));
        }
        ensure_parent(&root, &new_relative)?;
        if target.exists() {
            return Err((
                StatusCode::CONFLICT,
                format!("target already exists: {new_relative}"),
            ));
        }
        std::fs::rename(&source, &target).map_err(|error| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("could not rename {relative}: {error}"),
            )
        })?;
        let metadata = std::fs::metadata(&target).ok();
        coordinator
            .rescan_file(&scope_id, "editor", &new_relative)
            .map_err(|message| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("renamed file but rescan failed: {message}"),
                )
            })?;
        Ok((
            metadata.as_ref().map(|value| value.len()).unwrap_or(0),
            metadata.as_ref().map(mtime_ms).unwrap_or(0),
        ))
    })
    .await;
    match renamed {
        Ok(Ok((size, mtime_ms))) => Json(json!({
            "ok": true,
            "path": response_path,
            "previousPath": previous_path,
            "size": size,
            "mtimeMs": mtime_ms,
        }))
        .into_response(),
        Ok(Err((status, message))) => error_response(status, message),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("file rename task failed: {error}"),
        ),
    }
}

/// DELETE /api/scopes/{id}/file?path= - delete one file inside the scope.
pub(crate) async fn delete_scope_file(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<FileContentQuery>,
) -> Response {
    let (scope, root) = match scope_root(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let relative = match validate_relative_path(&query.path) {
        Ok(path) => path,
        Err((status, message)) => return error_response(status, message),
    };
    let Some(target) = contained(&root, &relative) else {
        return error_response(
            StatusCode::BAD_REQUEST,
            "path is outside the workspace".to_owned(),
        );
    };
    let response_path = relative.clone();
    let coordinator = Arc::clone(&state.rescan);
    let scope_id = scope.id.clone();
    let deleted = tokio::task::spawn_blocking(move || -> Result<(), FileError> {
        let _guard = SAVE_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let metadata = std::fs::metadata(&target)
            .map_err(|_| (StatusCode::NOT_FOUND, format!("file not found: {relative}")))?;
        if !metadata.is_file() {
            return Err((StatusCode::BAD_REQUEST, format!("not a file: {relative}")));
        }
        std::fs::remove_file(&target).map_err(|error| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("could not delete {relative}: {error}"),
            )
        })?;
        coordinator
            .rescan_file(&scope_id, "editor", &relative)
            .map_err(|message| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("deleted file but rescan failed: {message}"),
                )
            })?;
        Ok(())
    })
    .await;
    match deleted {
        Ok(Ok(())) => Json(json!({ "ok": true, "path": response_path })).into_response(),
        Ok(Err((status, message))) => error_response(status, message),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("file delete task failed: {error}"),
        ),
    }
}
