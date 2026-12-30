use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use fnscope_model::step_code_hash;
use serde::Deserialize;
use serde_json::json;

use super::file_paths::{
    peek_root, scope_scan_root, validate_relative_path, write_atomic, FileError, SAVE_LOCK,
};
use super::file_scan::{
    has_binary_extension, list_scope_directories_sync, list_scope_files_sync, mtime_ms,
    ScopeFileEntry, MAX_EDITABLE_BYTES,
};
use crate::agent::tools::filesystem::contained;
use crate::workspace;
use crate::workspace::ScopeConfig;
use crate::{error_response, unknown_scope, AppState};

/// JSON envelope headroom allowing worst-case JSON escaping of the content cap.
pub(crate) const FILE_SAVE_BODY_LIMIT_BYTES: usize = MAX_EDITABLE_BYTES * 6 + 64 * 1024;

/// Query for `GET /api/scopes/{id}/file/content`.
#[derive(Deserialize)]
pub(crate) struct FileContentQuery {
    pub(crate) path: String,
}

/// Body for `PUT /api/scopes/{id}/file`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SaveFileRequest {
    path: String,
    content: String,
    base_hash: String,
}

/// Result of one optimistic-concurrency save.
enum SaveOutcome {
    Saved {
        size: u64,
        mtime_ms: u64,
        hash: String,
    },
    Conflict {
        current_hash: String,
        current_mtime_ms: u64,
    },
}

/// Resolves a scope's canonical workspace root; manifest-only scopes have none.
pub(crate) fn scope_root(state: &AppState, id: &str) -> Result<(ScopeConfig, PathBuf), Response> {
    if !workspace::is_valid_scope_id(id) {
        return Err(unknown_scope(id));
    }
    let Some(scope) = state.registry.scope(id) else {
        return Err(unknown_scope(id));
    };
    let raw = scope_scan_root(&scope);
    if raw.as_os_str().is_empty() {
        return Err(error_response(
            StatusCode::BAD_REQUEST,
            "scope has no workspace root".to_owned(),
        ));
    }
    let root = raw.canonicalize().map_err(|error| {
        error_response(
            StatusCode::BAD_REQUEST,
            format!("workspace root is not readable: {error}"),
        )
    })?;
    if !root.is_dir() {
        return Err(error_response(
            StatusCode::BAD_REQUEST,
            "workspace root is not a directory".to_owned(),
        ));
    }
    Ok((scope, root))
}

/// GET /api/scopes/{id}/files - bounded workspace file inventory.
pub(crate) async fn list_scope_files(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let (_scope, root) = match scope_root(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let listed = tokio::task::spawn_blocking(move || {
        let (files, truncated) = list_scope_files_sync(&root);
        (files, list_scope_directories_sync(&root), truncated)
    })
    .await;
    match listed {
        Ok((files, directories, truncated)) => {
            let files: Vec<ScopeFileEntry> = files;
            Json(json!({
                "ok": true,
                "files": files,
                "directories": directories,
                "truncated": truncated,
            }))
            .into_response()
        }
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("file list task failed: {error}"),
        ),
    }
}

/// GET /api/scopes/{id}/file/content?path= - raw UTF-8 file contents with hash.
pub(crate) async fn read_scope_file_content(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<FileContentQuery>,
) -> Response {
    let (_scope, root) = match scope_root(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let relative = match validate_relative_path(&query.path) {
        Ok(path) => path,
        Err(error) => return error_response(error.0, error.1),
    };
    let response_path = relative.clone();
    let Some(target) = contained(&root, &relative) else {
        return error_response(
            StatusCode::BAD_REQUEST,
            "path is outside the workspace".to_owned(),
        );
    };
    let read =
        tokio::task::spawn_blocking(move || -> Result<(String, u64, u64, String), FileError> {
            if has_binary_extension(&target) {
                return Err((
                    StatusCode::UNSUPPORTED_MEDIA_TYPE,
                    format!("binary file cannot be edited: {relative}"),
                ));
            }
            let metadata = std::fs::metadata(&target)
                .map_err(|_| (StatusCode::NOT_FOUND, format!("file not found: {relative}")))?;
            if !metadata.is_file() {
                return Err((StatusCode::NOT_FOUND, format!("not a file: {relative}")));
            }
            if metadata.len() > MAX_EDITABLE_BYTES as u64 {
                return Err((
                    StatusCode::PAYLOAD_TOO_LARGE,
                    format!(
                        "file is larger than {} MiB",
                        MAX_EDITABLE_BYTES / (1024 * 1024)
                    ),
                ));
            }
            let bytes = std::fs::read(&target).map_err(|error| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("could not read {relative}: {error}"),
                )
            })?;
            if bytes.contains(&0) {
                return Err((
                    StatusCode::UNSUPPORTED_MEDIA_TYPE,
                    format!("binary file cannot be edited: {relative}"),
                ));
            }
            let content = String::from_utf8(bytes).map_err(|_| {
                (
                    StatusCode::UNSUPPORTED_MEDIA_TYPE,
                    format!("file is not valid UTF-8: {relative}"),
                )
            })?;
            let size = content.len() as u64;
            let hash = step_code_hash(&content);
            let mtime = mtime_ms(&metadata);
            Ok((content, size, mtime, hash))
        })
        .await;
    match read {
        Ok(Ok((content, size, mtime_ms, hash))) => Json(json!({
            "ok": true,
            "path": response_path,
            "content": content,
            "size": size,
            "mtimeMs": mtime_ms,
            "hash": hash,
            "readOnly": false,
        }))
        .into_response(),
        Ok(Err((status, message))) => error_response(status, message),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("file read task failed: {error}"),
        ),
    }
}

/// PUT /api/scopes/{id}/file - compare-and-swap save with atomic replace and rescan.
pub(crate) async fn save_scope_file(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(request): Json<SaveFileRequest>,
) -> Response {
    if request.content.len() > MAX_EDITABLE_BYTES {
        return error_response(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!(
                "content is larger than {} MiB",
                MAX_EDITABLE_BYTES / (1024 * 1024)
            ),
        );
    }
    if request.content.as_bytes().contains(&0) {
        return error_response(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "content cannot contain NUL bytes".to_owned(),
        );
    }
    let (scope, root) = match scope_root(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let relative = match validate_relative_path(&request.path) {
        Ok(path) => path,
        Err(error) => return error_response(error.0, error.1),
    };
    let response_path = relative.clone();
    let Some(target) = contained(&root, &relative) else {
        return error_response(
            StatusCode::BAD_REQUEST,
            "path is outside the workspace".to_owned(),
        );
    };
    if !target.is_file() {
        return error_response(StatusCode::NOT_FOUND, format!("file not found: {relative}"));
    }
    if has_binary_extension(&target) {
        return error_response(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            format!("binary file cannot be edited: {relative}"),
        );
    }
    let coordinator = Arc::clone(&state.rescan);
    let scope_id = scope.id.clone();
    let base_hash = request.base_hash;
    let content = request.content;
    let saved = tokio::task::spawn_blocking(move || -> Result<SaveOutcome, FileError> {
        let _save_guard = SAVE_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let metadata = std::fs::metadata(&target).map_err(|error| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("could not stat {relative}: {error}"),
            )
        })?;
        if metadata.len() > MAX_EDITABLE_BYTES as u64 {
            return Err((
                StatusCode::PAYLOAD_TOO_LARGE,
                format!(
                    "file is larger than {} MiB",
                    MAX_EDITABLE_BYTES / (1024 * 1024)
                ),
            ));
        }
        let bytes = std::fs::read(&target).map_err(|error| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("could not read {relative}: {error}"),
            )
        })?;
        if bytes.contains(&0) {
            return Err((
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                format!("binary file cannot be edited: {relative}"),
            ));
        }
        let disk = String::from_utf8(bytes).map_err(|_| {
            (
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                format!("file is not valid UTF-8: {relative}"),
            )
        })?;
        let current_hash = step_code_hash(&disk);
        if current_hash != base_hash {
            return Ok(SaveOutcome::Conflict {
                current_hash,
                current_mtime_ms: mtime_ms(&metadata),
            });
        }
        write_atomic(&root, &relative, &content)
            .map_err(|message| (StatusCode::INTERNAL_SERVER_ERROR, message))?;
        let next_meta = std::fs::metadata(&target).ok();
        coordinator
            .rescan_file(&scope_id, "editor", &relative)
            .map_err(|message| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("saved file but rescan failed: {message}"),
                )
            })?;
        Ok(SaveOutcome::Saved {
            size: content.len() as u64,
            mtime_ms: next_meta.as_ref().map(mtime_ms).unwrap_or(0),
            hash: step_code_hash(&content),
        })
    })
    .await;
    match saved {
        Ok(Ok(SaveOutcome::Saved {
            size,
            mtime_ms,
            hash,
        })) => Json(json!({
            "ok": true,
            "path": response_path,
            "size": size,
            "mtimeMs": mtime_ms,
            "hash": hash,
        }))
        .into_response(),
        Ok(Ok(SaveOutcome::Conflict {
            current_hash,
            current_mtime_ms,
        })) => (
            StatusCode::CONFLICT,
            Json(json!({
                "error": "file changed on disk",
                "currentHash": current_hash,
                "currentMtimeMs": current_mtime_ms,
            })),
        )
            .into_response(),
        Ok(Err((status, message))) => error_response(status, message),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("file save task failed: {error}"),
        ),
    }
}
