//! Workspace-wide text search for the repository search modal.

use std::path::Path;
use std::sync::Arc;

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};

use super::file_routes::scope_root;
use super::file_scan::{list_scope_files_sync, MAX_EDITABLE_BYTES};
use crate::{error_response, AppState};

/// Query for `GET /api/scopes/{id}/search`.
#[derive(Deserialize)]
pub(crate) struct RepoSearchQuery {
    q: String,
    limit: Option<usize>,
}

/// One matching line returned to the repository search modal.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RepoSearchMatch {
    pub(crate) path: String,
    pub(crate) line: usize,
    pub(crate) text: String,
}

/// Synchronous bounded search over the scope's editable text inventory.
pub(crate) fn search_scope_files_sync(
    root: &Path,
    query: &str,
    limit: usize,
) -> (Vec<RepoSearchMatch>, bool, usize) {
    let needle = query.trim().to_lowercase();
    let (files, _) = list_scope_files_sync(root);
    let mut matches = Vec::new();
    let mut truncated = false;
    let mut scanned_files = 0usize;
    if needle.is_empty() {
        return (matches, false, 0);
    }
    for file in files {
        if file.size as usize > MAX_EDITABLE_BYTES {
            continue;
        }
        let path = root.join(&file.path);
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        scanned_files += 1;
        for (index, line) in text.lines().enumerate() {
            if !line.to_lowercase().contains(&needle) {
                continue;
            }
            if matches.len() >= limit {
                truncated = true;
                return (matches, truncated, scanned_files);
            }
            let trimmed = line.trim();
            let preview: String = if trimmed.chars().count() > 240 {
                let mut short: String = trimmed.chars().take(237).collect();
                short.push_str("...");
                short
            } else {
                trimmed.to_owned()
            };
            matches.push(RepoSearchMatch {
                path: file.path.clone(),
                line: index + 1,
                text: preview,
            });
        }
    }
    (matches, truncated, scanned_files)
}

/// GET /api/scopes/{id}/search?q=&limit= - bounded case-insensitive text search.
pub(crate) async fn search_scope_files(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<RepoSearchQuery>,
) -> Response {
    let q = query.q.trim().to_owned();
    if q.is_empty() {
        return error_response(
            StatusCode::BAD_REQUEST,
            "search query is required".to_owned(),
        );
    }
    let limit = query.limit.unwrap_or(100).clamp(1, 300);
    let (_scope, root) = match scope_root(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let searched =
        tokio::task::spawn_blocking(move || search_scope_files_sync(&root, &q, limit)).await;
    match searched {
        Ok((matches, truncated, scanned_files)) => Json(serde_json::json!({
            "ok": true,
            "matches": matches,
            "truncated": truncated,
            "scannedFiles": scanned_files,
        }))
        .into_response(),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("search task failed: {error}"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_search_matches_lines_case_insensitively_and_truncates() {
        let root = std::env::temp_dir().join(format!(
            "fnscope-repo-search-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        std::fs::create_dir_all(root.join("src")).expect("dir");
        std::fs::write(
            root.join("src/app.ts"),
            "export function hello() {\n  return 'WORLD';\n}\n// world again\n",
        )
        .expect("write");
        std::fs::write(root.join("README.md"), "World docs\nother\n").expect("write");

        let (matches, truncated, scanned) = search_scope_files_sync(&root, "world", 10);
        assert_eq!(scanned, 2);
        assert_eq!(truncated, false);
        assert_eq!(matches.len(), 3);
        assert_eq!(matches[0].path, "README.md");
        assert_eq!(matches[0].line, 1);
        assert!(matches
            .iter()
            .any(|entry| entry.path == "src/app.ts" && entry.line == 2));

        let (limited, cut, _) = search_scope_files_sync(&root, "world", 2);
        assert_eq!(limited.len(), 2);
        assert!(cut);
        let (empty, none, zero) = search_scope_files_sync(&root, "   ", 10);
        assert!(empty.is_empty() && !none && zero == 0);
        let _ = std::fs::remove_dir_all(root);
    }
}
