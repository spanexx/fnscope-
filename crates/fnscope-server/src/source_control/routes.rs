//! Additive unified Source Control route over the existing ledger and artifact rows.

use super::changes_routes::{
    stored_added_steps, stored_string_list, ChangeEventView, FunctionChangeView,
};
use crate::*;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use std::path::Path;

/// Query for the unified Source Control view.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SourceControlQuery {
    /// Newest rows to return; clamped to 1..=200.
    #[serde(default)]
    pub(crate) limit: Option<usize>,
}

/// One artifact row as the Source Control drawer consumes it.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SourceControlArtifactView {
    pub(crate) id: String,
    pub(crate) project_id: String,
    pub(crate) kind: String,
    pub(crate) artifact_id: String,
    pub(crate) title: String,
    pub(crate) change_kind: String,
    pub(crate) subtitle: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) diff_text: Option<String>,
    pub(crate) source: String,
    pub(crate) pending_approval: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) reviewed_at: Option<String>,
    pub(crate) created_at: String,
}

/// GET /api/scopes/{id}/source-control - unified ledger + artifact change view.
pub(crate) async fn scoped_source_control(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<SourceControlQuery>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return Json(json!({
            "events": [], "changes": [], "artifacts": [],
            "counts": { "changedFiles": 0, "changedBlueprints": 0, "pending": 0, "total": 0 }
        }))
        .into_response();
    };
    let Some(root) = scope.project_root.clone() else {
        return Json(json!({
            "events": [], "changes": [], "artifacts": [],
            "counts": { "changedFiles": 0, "changedBlueprints": 0, "pending": 0, "total": 0 }
        }))
        .into_response();
    };
    let limit = query.limit.unwrap_or(100).clamp(1, 200);
    let loaded = tokio::task::spawn_blocking(move || {
        let root_path = Path::new(&root);
        let (events, mut changes) = store.list_project_changes(root_path, false, limit)?;
        changes.truncate(limit);
        let mut artifacts = store.list_source_control_artifacts(root_path, limit)?;
        artifacts.extend(store.pending_goal_proposal_changes(root_path, limit)?);
        artifacts.sort_by(|left, right| {
            right
                .created_at
                .cmp(&left.created_at)
                .then_with(|| right.id.cmp(&left.id))
        });
        artifacts.truncate(limit);
        Ok::<_, anyhow::Error>((events, changes, artifacts))
    })
    .await;
    match loaded {
        Ok(Ok((events, changes, artifacts))) => {
            let files: std::collections::BTreeSet<String> = changes
                .iter()
                .map(|change| change.file_path.clone())
                .filter(|path| !path.is_empty())
                .collect();
            let pending_changes = changes
                .iter()
                .filter(|change| change.reviewed_at.is_none())
                .count();
            let pending_artifacts = artifacts
                .iter()
                .filter(|artifact| artifact.reviewed_at.is_none())
                .count();
            let events: Vec<ChangeEventView> = events
                .into_iter()
                .map(|event| ChangeEventView {
                    id: event.id,
                    project_id: event.project_id,
                    revision: event.revision,
                    source: event.source,
                    changed_paths: stored_string_list(&event.changed_paths_json),
                    added_count: event.added_count,
                    modified_count: event.modified_count,
                    removed_count: event.removed_count,
                    moved_count: event.moved_count,
                    formatted_count: event.formatted_count,
                    created_at: event.created_at,
                })
                .collect();
            let changes: Vec<FunctionChangeView> = changes
                .into_iter()
                .map(|change| FunctionChangeView {
                    id: change.id,
                    event_id: change.event_id,
                    revision: change.revision,
                    function_id: change.function_id,
                    function_name: change.function_name,
                    file_path: change.file_path,
                    change_kind: change.change_kind,
                    added_lines: change.added_lines,
                    removed_lines: change.removed_lines,
                    diff_text: change.diff_text,
                    prev_ast_hash: change.prev_ast_hash,
                    next_ast_hash: change.next_ast_hash,
                    changed_step_ids: stored_added_steps(change.changed_step_ids_json.as_deref()),
                    reviewed_at: change.reviewed_at,
                    created_at: change.created_at,
                })
                .collect();
            let artifacts: Vec<SourceControlArtifactView> = artifacts
                .into_iter()
                .map(|artifact| {
                    let pending_approval = artifact.id.starts_with("goalproposal:");
                    SourceControlArtifactView {
                        id: artifact.id,
                        project_id: artifact.project_id,
                        kind: artifact.kind,
                        artifact_id: artifact.artifact_id,
                        title: artifact.title,
                        change_kind: artifact.change_kind,
                        subtitle: artifact.subtitle,
                        diff_text: artifact.diff_text,
                        source: artifact.source,
                        pending_approval,
                        reviewed_at: artifact.reviewed_at,
                        created_at: artifact.created_at,
                    }
                })
                .collect();
            let changed_files = files.len();
            let changed_blueprints = artifacts.len();
            Json(json!({
                "events": events,
                "changes": changes,
                "artifacts": artifacts,
                "counts": {
                    "changedFiles": changed_files,
                    "changedBlueprints": changed_blueprints,
                    "pending": pending_changes + pending_artifacts,
                    "total": changed_files + changed_blueprints,
                }
            }))
            .into_response()
        }
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not read source control: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("source control task failed: {error}"),
        ),
    }
}

/// Body of the source-control review route.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SourceControlReviewRequest {
    /// Artifact row ids to mark reviewed.
    #[serde(default)]
    pub(crate) artifact_ids: Vec<String>,
    /// Function ids to mark reviewed.
    #[serde(default)]
    pub(crate) function_ids: Vec<String>,
    /// Marks every unreviewed ledger and artifact row.
    #[serde(default)]
    pub(crate) all: bool,
}

/// POST /api/scopes/{id}/source-control/review - acknowledge artifact/file changes.
pub(crate) async fn scoped_review_source_control(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<SourceControlReviewRequest>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return unknown_scope(&id);
    };
    if !body.all && body.artifact_ids.is_empty() && body.function_ids.is_empty() {
        return error_response(
            StatusCode::BAD_REQUEST,
            "artifactIds, functionIds or all is required".to_owned(),
        );
    }
    let Some(root) = scope.project_root.clone() else {
        return Json(json!({ "reviewed": 0 })).into_response();
    };
    let reviewed = tokio::task::spawn_blocking(move || {
        let root_path = Path::new(&root);
        let mut reviewed = 0;
        if body.all {
            reviewed += store.mark_source_control_artifacts_reviewed(root_path, None)?;
            reviewed += store.mark_project_changes_reviewed(root_path, None)?;
        } else {
            if !body.artifact_ids.is_empty() {
                reviewed += store
                    .mark_source_control_artifacts_reviewed(root_path, Some(&body.artifact_ids))?;
            }
            if !body.function_ids.is_empty() {
                reviewed +=
                    store.mark_project_changes_reviewed(root_path, Some(&body.function_ids))?;
            }
        }
        Ok::<_, anyhow::Error>(reviewed)
    })
    .await;
    match reviewed {
        Ok(Ok(count)) => Json(json!({ "reviewed": count })).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not review source control: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("source control review task failed: {error}"),
        ),
    }
}
