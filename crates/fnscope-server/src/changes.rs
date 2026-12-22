//! HTTP routes for Change Blueprint preview/apply/promotion (schema 23).
//!
//! Preview always runs first. Apply is a guarded targeted hunk replacement:
//! every patch's base hash and exact old text are checked before any write,
//! files are written with only those spans replaced, the project is rescanned,
//! and linked annotations resolve with `resolved_by = "apply"` only after the
//! verified rescan succeeds. Agents have no tool to apply or promote.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use fnscope_model::{step_code_hash, ChangeBlueprint, ChangePatch};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Component, Path as FsPath};
use std::sync::Arc;

use crate::{error_response, schema_scope, AppState};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PreviewInput {
    #[serde(default)]
    title: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    annotation_ids: Vec<String>,
    #[serde(default)]
    patches: Vec<ChangePatch>,
}

fn bad_request(error: impl std::fmt::Display) -> Response {
    error_response(StatusCode::BAD_REQUEST, error.to_string())
}

fn blocking_error(label: &str, error: impl std::fmt::Display) -> Response {
    error_response(
        StatusCode::INTERNAL_SERVER_ERROR,
        format!("{label}: {error}"),
    )
}

fn safe_relative_file(id: &str) -> bool {
    if id.trim().is_empty() {
        return false;
    }
    let path = FsPath::new(id);
    !path.is_absolute()
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}

/// Finds the unique (or line-matched) occurrence of `old_text` and returns its byte offset.
fn locate_hunk(content: &str, patch: &ChangePatch, label: &str) -> Result<usize, String> {
    if patch.old_text.is_empty() {
        return Err(format!("{label}: oldText must not be empty"));
    }
    if patch.old_text == content {
        return Err(format!(
            "{label}: full-file rewrites are not allowed; provide a targeted hunk"
        ));
    }
    let mut offsets = Vec::new();
    let mut from = 0usize;
    while let Some(found) = content[from..].find(&patch.old_text) {
        let absolute = from + found;
        offsets.push(absolute);
        from = absolute + patch.old_text.len();
        if from >= content.len() {
            break;
        }
    }
    if offsets.is_empty() {
        return Err(format!("{label}: exact hunk not found in file"));
    }
    let line_of = |offset: usize| -> u32 {
        content[..offset]
            .bytes()
            .filter(|byte| *byte == b'\n')
            .count() as u32
            + 1
    };
    if let Some(start) = patch.start_line {
        let end = patch.end_line.unwrap_or(start);
        for offset in &offsets {
            let hunk_start = line_of(*offset);
            let hunk_end = line_of(offset + patch.old_text.len().saturating_sub(1));
            if hunk_start == start && hunk_end <= end {
                return Ok(*offset);
            }
        }
        return Err(format!(
            "{label}: hunk does not match startLine {start}..{end}"
        ));
    }
    if offsets.len() > 1 {
        return Err(format!(
            "{label}: hunk occurs {} times; narrow it or provide startLine/endLine",
            offsets.len()
        ));
    }
    Ok(offsets[0])
}

/// GET /api/scopes/{id}/change-blueprints?status=all|preview|applied|promoted|rejected|stale
pub(crate) async fn list_change_blueprints(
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
        let blueprints = store.list_change_blueprints(FsPath::new(&root), filter.as_deref())?;
        let counts = store.change_blueprint_counts(FsPath::new(&root))?;
        Ok::<_, anyhow::Error>((blueprints, counts))
    })
    .await;
    match loaded {
        Ok(Ok((blueprints, counts))) => {
            Json(json!({ "changeBlueprints": blueprints, "counts": counts })).into_response()
        }
        Ok(Err(error)) => bad_request(format!("could not list change blueprints: {error}")),
        Err(error) => blocking_error("change blueprint task failed", error),
    }
}

/// POST /api/scopes/{id}/change-blueprints — always creates a preview, never writes files.
pub(crate) async fn create_change_blueprint(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let input: PreviewInput = match serde_json::from_value(body) {
        Ok(input) => input,
        Err(error) => return bad_request(format!("invalid change preview: {error}")),
    };
    let created = tokio::task::spawn_blocking(move || -> Result<ChangeBlueprint, String> {
        if input.title.trim().is_empty() {
            return Err("change preview title is required".to_owned());
        }
        if input.patches.is_empty() {
            return Err("a change preview needs at least one targeted patch".to_owned());
        }
        let root_path = FsPath::new(&root);
        let mut patches = Vec::with_capacity(input.patches.len());
        for (index, patch) in input.patches.iter().enumerate() {
            let label = format!("patch {}", index + 1);
            let file_path = patch.file_path.trim();
            if !safe_relative_file(file_path) {
                return Err(format!("{label}: invalid relative file path `{file_path}`"));
            }
            let content = std::fs::read_to_string(root_path.join(file_path))
                .map_err(|error| format!("{label}: could not read `{file_path}`: {error}"))?;
            // Validate the hunk now; the same check runs again on apply.
            let _ = locate_hunk(&content, patch, &label)?;
            if matches!(
                (patch.start_line, patch.end_line),
                (Some(start), Some(end)) if start == 0 || end < start
            ) || patch.start_line.is_some() != patch.end_line.is_some()
            {
                return Err(format!("{label}: invalid line span"));
            }
            patches.push(ChangePatch {
                id: patch.id.trim().to_owned(),
                file_path: file_path.to_owned(),
                base_hash: step_code_hash(&content),
                start_line: patch.start_line,
                end_line: patch.end_line,
                old_text: patch.old_text.clone(),
                replacement: patch.replacement.clone(),
                status: "preview".to_owned(),
                applied_at: None,
            });
        }
        store
            .create_change_blueprint(
                root_path,
                &ChangeBlueprint {
                    title: input.title.trim().to_owned(),
                    summary: input.summary.trim().to_owned(),
                    annotation_ids: input.annotation_ids.clone(),
                    patches,
                    ..ChangeBlueprint::default()
                },
            )
            .map_err(|error| format!("could not create change preview: {error}"))
    })
    .await;
    match created {
        Ok(Ok(blueprint)) => Json(blueprint).into_response(),
        Ok(Err(message)) => bad_request(message),
        Err(error) => blocking_error("change blueprint task failed", error),
    }
}

/// GET /api/scopes/{id}/change-blueprints/{change_id}
pub(crate) async fn change_blueprint_detail(
    State(state): State<Arc<AppState>>,
    Path((id, change_id)): Path<(String, String)>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let lookup = change_id.clone();
    let loaded = tokio::task::spawn_blocking(move || {
        store.get_change_blueprint(FsPath::new(&root), &lookup)
    })
    .await;
    match loaded {
        Ok(Ok(Some(blueprint))) => Json(blueprint).into_response(),
        Ok(Ok(None)) => error_response(
            StatusCode::NOT_FOUND,
            format!("unknown change blueprint: {change_id}"),
        ),
        Ok(Err(error)) => bad_request(format!("could not read change blueprint: {error}")),
        Err(error) => blocking_error("change blueprint task failed", error),
    }
}

/// POST /api/scopes/{id}/change-blueprints/{change_id}/apply
pub(crate) async fn apply_change_blueprint(
    State(state): State<Arc<AppState>>,
    Path((id, change_id)): Path<(String, String)>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let coordinator = Arc::clone(&state.rescan);
    let project_scope_id = id.clone();
    let lookup = change_id.clone();
    let applied = tokio::task::spawn_blocking(move || -> Result<ChangeBlueprint, String> {
        let root_path = FsPath::new(&root);
        let blueprint = store
            .get_change_blueprint(root_path, &lookup)
            .map_err(|error| format!("could not read change blueprint: {error}"))?
            .ok_or_else(|| format!("unknown change blueprint: {lookup}"))?;
        if blueprint.status != "preview" {
            return Err(format!(
                "change blueprint {} is not a preview (status: {})",
                blueprint.id, blueprint.status
            ));
        }
        if blueprint.patches.is_empty() {
            return Err("change blueprint has no patches".to_owned());
        }
        // Validate every patch against current disk contents before writing anything.
        let mut originals: HashMap<String, String> = HashMap::new();
        let mut working: HashMap<String, String> = HashMap::new();
        let mut order: Vec<String> = Vec::new();
        let stale = |message: String| {
            let _ = store.update_change_blueprint_status(root_path, &lookup, "stale");
            message
        };
        for (index, patch) in blueprint.patches.iter().enumerate() {
            let label = format!("patch {}", index + 1);
            let file_path = patch.file_path.as_str();
            if !safe_relative_file(file_path) {
                return Err(stale(format!(
                    "{label}: invalid relative file path `{file_path}`"
                )));
            }
            if !originals.contains_key(file_path) {
                let disk = std::fs::read_to_string(root_path.join(file_path)).map_err(|error| {
                    stale(format!("{label}: could not read `{file_path}`: {error}"))
                })?;
                if step_code_hash(&disk) != patch.base_hash {
                    return Err(stale(format!(
                        "{label}: base hash mismatch in `{file_path}`; file changed since preview"
                    )));
                }
                originals.insert(file_path.to_owned(), disk.clone());
                working.insert(file_path.to_owned(), disk);
                order.push(file_path.to_owned());
            }
            let current = working.get_mut(file_path).expect("file working copy");
            let offset = locate_hunk(current, patch, &label).map_err(stale)?;
            let end = offset + patch.old_text.len();
            current.replace_range(offset..end, &patch.replacement);
        }
        // Write only the targets whose content changed.
        for file_path in &order {
            let original = originals.get(file_path).expect("original");
            let next = working.get(file_path).expect("working");
            if original != next {
                std::fs::write(root_path.join(file_path), next).map_err(|error| {
                    format!("could not write `{file_path}` after validation: {error}")
                })?;
            }
        }
        // The coordinator owns every graph write, so a later agent flush sees
        // this scan's fingerprint instead of repeating it.
        coordinator
            .rescan(&project_scope_id, "manual")
            .map(|_| ())
            .map_err(|error| format!("patches written but rescan failed: {error}"))?;
        let applied = store
            .update_change_blueprint_status(root_path, &lookup, "applied")
            .map_err(|error| format!("could not mark change blueprint applied: {error}"))?
            .ok_or_else(|| format!("unknown change blueprint: {lookup}"))?;
        for annotation_id in &blueprint.annotation_ids {
            let _ = store.link_annotation_change(root_path, annotation_id, &blueprint.id);
            let _ =
                store.set_annotation_status(root_path, annotation_id, "resolved", Some("apply"));
        }
        Ok(applied)
    })
    .await;
    match applied {
        Ok(Ok(blueprint)) => Json(blueprint).into_response(),
        Ok(Err(message)) => bad_request(message),
        Err(error) => blocking_error("change blueprint task failed", error),
    }
}

/// POST /api/scopes/{id}/change-blueprints/{change_id}/promote
pub(crate) async fn promote_change_blueprint(
    State(state): State<Arc<AppState>>,
    Path((id, change_id)): Path<(String, String)>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let lookup = change_id.clone();
    let promoted = tokio::task::spawn_blocking(move || -> Result<ChangeBlueprint, String> {
        let root_path = FsPath::new(&root);
        let blueprint = store
            .get_change_blueprint(root_path, &lookup)
            .map_err(|error| format!("could not read change blueprint: {error}"))?
            .ok_or_else(|| format!("unknown change blueprint: {lookup}"))?;
        if blueprint.status != "applied" {
            return Err(format!(
                "only an applied change blueprint can be promoted (status: {})",
                blueprint.status
            ));
        }
        store
            .update_change_blueprint_status(root_path, &lookup, "promoted")
            .map_err(|error| format!("could not promote change blueprint: {error}"))?
            .ok_or_else(|| format!("unknown change blueprint: {lookup}"))
    })
    .await;
    match promoted {
        Ok(Ok(blueprint)) => Json(blueprint).into_response(),
        Ok(Err(message)) => bad_request(message),
        Err(error) => blocking_error("change blueprint task failed", error),
    }
}

/// POST /api/scopes/{id}/change-blueprints/{change_id}/reject
pub(crate) async fn reject_change_blueprint(
    State(state): State<Arc<AppState>>,
    Path((id, change_id)): Path<(String, String)>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let lookup = change_id.clone();
    let rejected = tokio::task::spawn_blocking(move || -> Result<ChangeBlueprint, String> {
        let root_path = FsPath::new(&root);
        let blueprint = store
            .get_change_blueprint(root_path, &lookup)
            .map_err(|error| format!("could not read change blueprint: {error}"))?
            .ok_or_else(|| format!("unknown change blueprint: {lookup}"))?;
        if blueprint.status != "preview" && blueprint.status != "stale" {
            return Err(format!(
                "only a preview or stale change blueprint can be rejected (status: {})",
                blueprint.status
            ));
        }
        store
            .update_change_blueprint_status(root_path, &lookup, "rejected")
            .map_err(|error| format!("could not reject change blueprint: {error}"))?
            .ok_or_else(|| format!("unknown change blueprint: {lookup}"))
    })
    .await;
    match rejected {
        Ok(Ok(blueprint)) => Json(blueprint).into_response(),
        Ok(Err(message)) => bad_request(message),
        Err(error) => blocking_error("change blueprint task failed", error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patch(old_text: &str, start: Option<u32>, end: Option<u32>) -> ChangePatch {
        ChangePatch {
            file_path: "src/room.ts".to_owned(),
            base_hash: "fnv1a:base".to_owned(),
            old_text: old_text.to_owned(),
            start_line: start,
            end_line: end,
            ..ChangePatch::default()
        }
    }

    #[test]
    fn locate_hunk_rejects_full_file_rewrites_and_matches_targeted_lines() {
        let content = "line1\nstatus: string;\nline3\nstatus: string;\n";
        let full = patch(content, None, None);
        assert!(locate_hunk(content, &full, "patch 1")
            .expect_err("full file")
            .contains("full-file rewrites are not allowed"));
        let ambiguous = patch("status: string;", None, None);
        assert!(locate_hunk(content, &ambiguous, "patch 1")
            .expect_err("ambiguous")
            .contains("occurs 2 times"));
        let line4 = patch("status: string;", Some(4), Some(4));
        assert_eq!(
            locate_hunk(content, &line4, "patch 1").expect("line match"),
            content.find("line3").unwrap() + 6
        );
        let wrong_line = patch("status: string;", Some(3), Some(3));
        assert!(locate_hunk(content, &wrong_line, "patch 1").is_err());
        let missing = patch("missing", None, None);
        assert!(locate_hunk(content, &missing, "patch 1")
            .expect_err("missing")
            .contains("not found"));
        // Unknown fields such as a full-file `content` rewrite are rejected at deserialization.
        assert!(serde_json::from_value::<ChangePatch>(json!({
            "filePath": "a.ts",
            "content": "whole file rewrite"
        }))
        .is_err());
    }
}
