use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use axum::http::StatusCode;

use crate::agent::tools::filesystem::contained;
use crate::workspace::ScopeConfig;
use crate::AppState;

/// HTTP error tuple shared by the workspace file routes.
pub(crate) type FileError = (StatusCode, String);

/// Serializes compare-and-swap saves so two writers cannot both pass baseHash.
pub(crate) static SAVE_LOCK: Mutex<()> = Mutex::new(());

/// Counter keeps temp names unique when two saves race inside one process.
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// One scope's configured scan root, falling back to its stored project root.
pub(crate) fn scope_scan_root(scope: &ScopeConfig) -> PathBuf {
    if scope.scan_root.as_os_str().is_empty() {
        scope
            .project_root
            .as_deref()
            .map(PathBuf::from)
            .unwrap_or_default()
    } else {
        scope.scan_root.clone()
    }
}

/// Accepts a breadcrumb `root` only when it names a registered project root.
pub(crate) fn peek_root(state: &AppState, scope: &ScopeConfig, requested: Option<&str>) -> PathBuf {
    if let Some(raw) = requested.map(str::trim).filter(|value| !value.is_empty()) {
        if let Ok(candidate) = PathBuf::from(raw).canonicalize() {
            let registered = state.registry.scopes().into_iter().any(|entry| {
                let scan = entry.scan_root.canonicalize().ok();
                let project = entry
                    .project_root
                    .as_deref()
                    .and_then(|root| PathBuf::from(root).canonicalize().ok());
                scan.as_deref() == Some(candidate.as_path())
                    || project.as_deref() == Some(candidate.as_path())
            });
            if registered {
                return candidate;
            }
        }
    }
    scope_scan_root(scope)
}

/// Rejects empty, absolute, trailing-separator, parent or non-normal paths.
pub(crate) fn validate_relative_path(raw: &str) -> Result<String, FileError> {
    if raw.trim().is_empty() {
        return Err((StatusCode::BAD_REQUEST, "path is required".to_owned()));
    }
    if raw.contains('\0') {
        return Err((
            StatusCode::BAD_REQUEST,
            "path contains an invalid character".to_owned(),
        ));
    }
    let mut trimmed = raw;
    while let Some(rest) = trimmed.strip_prefix("./") {
        trimmed = rest;
    }
    if trimmed.ends_with('/') || trimmed.ends_with('\\') {
        return Err((StatusCode::BAD_REQUEST, "path must name a file".to_owned()));
    }
    let candidate = Path::new(trimmed);
    if candidate.is_absolute()
        || !candidate
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
    {
        return Err((
            StatusCode::BAD_REQUEST,
            "path must be a relative file inside the workspace".to_owned(),
        ));
    }
    Ok(trimmed.replace('\\', "/"))
}

/// Writes a file through a same-directory temp file plus rename, matching codegen.
pub(crate) fn write_atomic(root: &Path, relative: &str, content: &str) -> Result<(), String> {
    let target = contained(root, relative)
        .filter(|path| path.is_file())
        .ok_or_else(|| format!("file not found: {relative}"))?;
    let parent = target
        .parent()
        .ok_or_else(|| format!("file has no parent directory: {relative}"))?;
    let root_canon = root
        .canonicalize()
        .map_err(|error| format!("workspace root is not readable: {error}"))?;
    let parent_canon = parent
        .canonicalize()
        .map_err(|error| format!("parent directory is not readable: {error}"))?;
    if !parent_canon.starts_with(&root_canon) {
        return Err(format!("path escapes the workspace: {relative}"));
    }
    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let suffix = format!("{}-{counter}", std::process::id());
    let temp = parent.join(format!(".fnscope-tmp-{suffix}"));
    if let Err(error) = std::fs::write(&temp, content) {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("could not write temporary file: {error}"));
    }
    if let Ok(metadata) = std::fs::metadata(&target) {
        let _ = std::fs::set_permissions(&temp, metadata.permissions());
    }
    match std::fs::rename(&temp, &target) {
        Ok(()) => Ok(()),
        Err(_) if target.exists() => {
            // Windows cannot rename over an existing file; preserve the old
            // target as a backup until the replacement lands, then remove it.
            let backup = parent.join(format!(".fnscope-bak-{suffix}"));
            if let Err(backup_error) = std::fs::rename(&target, &backup) {
                let _ = std::fs::remove_file(&temp);
                return Err(format!("could not replace {relative}: {backup_error}"));
            }
            match std::fs::rename(&temp, &target) {
                Ok(()) => {
                    let _ = std::fs::remove_file(&backup);
                    Ok(())
                }
                Err(rename_error) => {
                    let _ = std::fs::rename(&backup, &target);
                    let _ = std::fs::remove_file(&temp);
                    Err(format!("could not replace {relative}: {rename_error}"))
                }
            }
        }
        Err(error) => {
            let _ = std::fs::remove_file(&temp);
            Err(format!("could not replace {relative}: {error}"))
        }
    }
}
