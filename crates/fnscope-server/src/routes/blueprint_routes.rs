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

/// Serves one store-backed scope's blueprint, or 404 for unknown/manifest-only scopes.
pub(crate) async fn scoped_blueprint(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(root) = scope.project_root.clone() else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    let loaded = tokio::task::spawn_blocking(move || store.blueprint(Path::new(&root))).await;
    match loaded {
        Ok(Ok(Some(blueprint))) => Json(blueprint).into_response(),
        Ok(Ok(None)) => error_response(
            StatusCode::NOT_FOUND,
            "no blueprint saved for this scope".to_owned(),
        ),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not read blueprint: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("blueprint task failed: {error}"),
        ),
    }
}

/// Runs the deterministic gap-check over one scope; read-only, never applies a patch.
pub(crate) async fn scoped_blueprint_check(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let checked = tokio::task::spawn_blocking(move || {
        let snapshot = store.blueprint_snapshot(Path::new(&root))?;
        Ok::<_, anyhow::Error>(fnscope_core::check_blueprint(&snapshot))
    })
    .await;
    match checked {
        Ok(Ok(check)) => Json(check).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not check blueprint: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("blueprint check task failed: {error}"),
        ),
    }
}

/// Reads the selected issue ids from a fix/annotate JSON body; missing is empty.
pub(crate) fn inspect_issue_ids(body: &Value) -> Vec<String> {
    body.get("issueIds")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Runs the internal five-check Blueprint inspection; read-only.
pub(crate) async fn scoped_blueprint_inspect(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let inspected = tokio::task::spawn_blocking(move || {
        blueprint_inspect::inspect_scope(&store, Path::new(&root), &id)
    })
    .await;
    match inspected {
        Ok(Ok(inspection)) => Json(inspection).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not inspect blueprint: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("blueprint inspect task failed: {error}"),
        ),
    }
}

/// Applies selected deterministic repairs by issue id, then returns the fresh inspection.
pub(crate) async fn scoped_blueprint_inspect_fix(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<Value>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let issue_ids = inspect_issue_ids(&body);
    let fixed = tokio::task::spawn_blocking(move || {
        blueprint_inspect::fix_scope(&store, Path::new(&root), &id, &issue_ids)
    })
    .await;
    match fixed {
        Ok(Ok(outcome)) => {
            if let Some(response) = refresh_after_schema_write(&state) {
                return response;
            }
            Json(json!({
                "inspection": outcome.inspection,
                "applied": outcome.applied,
                "skipped": outcome.skipped,
            }))
            .into_response()
        }
        Ok(Err(error)) => error_response(
            StatusCode::BAD_REQUEST,
            format!("could not apply blueprint fixes: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("blueprint fix task failed: {error}"),
        ),
    }
}

/// Creates durable agent-authored annotations for selected review issues.
pub(crate) async fn scoped_blueprint_inspect_annotations(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<Value>,
) -> Response {
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let issue_ids = inspect_issue_ids(&body);
    let annotated = tokio::task::spawn_blocking(move || {
        blueprint_inspect::annotate_scope(&store, Path::new(&root), &id, &issue_ids)
    })
    .await;
    match annotated {
        Ok(Ok(outcome)) => Json(json!({
            "inspection": outcome.inspection,
            "annotations": outcome.annotations,
            "skipped": outcome.skipped,
        }))
        .into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::BAD_REQUEST,
            format!("could not create blueprint annotations: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("blueprint annotation task failed: {error}"),
        ),
    }
}

/// Body for a dry-run or apply generation request; both flags default to false.
#[derive(serde::Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GenerateRequest {
    /// Build the plan only and leave the disk and graph untouched.
    #[serde(default)]
    pub(crate) dry_run: bool,
    /// Allow replacing a target that lacks the generated marker.
    #[serde(default)]
    pub(crate) overwrite: bool,
}

/// Result of one generation pass, including the "everything blocked" conflict flag.
pub(crate) struct GenerateOutcome {
    /// Plan shared by the dry-run response and the apply response.
    pub(crate) plan: fnscope_model::GeneratePlan,
    /// True when an apply had no writable file because every target is unowned.
    pub(crate) conflict: bool,
}

/// Plans, optionally applies, then re-scans so generated functions enter the graph.
pub(crate) async fn scoped_generate(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<GenerateRequest>, JsonRejection>,
) -> Response {
    let Json(request) = match payload {
        Ok(payload) => payload,
        Err(error) => {
            return error_response(
                StatusCode::BAD_REQUEST,
                format!("invalid generate body: {error}"),
            )
        }
    };
    let (store, root) = match schema_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let root_path = PathBuf::from(&root);
    let dry_run = request.dry_run;
    let overwrite = request.overwrite;
    let outcome = tokio::task::spawn_blocking(move || -> anyhow::Result<GenerateOutcome> {
        let snapshot = store.blueprint_snapshot(&root_path)?;
        let input = fnscope_core::GenerateInput {
            root: &root_path,
            blueprint: snapshot.blueprint.as_ref(),
            schemas: &snapshot.schemas,
            drafts: &snapshot.drafts,
            overwrite,
        };
        let mut plan = fnscope_core::plan_generation(&input)?;
        let all_blocked = !plan.files.is_empty()
            && plan.created == 0
            && plan.updated == 0
            && plan.blocked == plan.files.len();
        if dry_run || all_blocked {
            return Ok(GenerateOutcome {
                conflict: !dry_run && all_blocked,
                plan,
            });
        }
        fnscope_core::apply_generation(&input, &plan)?;
        plan.applied = true;

        // Re-scan with the same canonical root the registry stores so the new
        // functions appear in the existing graph and every UI view.
        let options = fnscope_core::ScanOptions {
            target_dir: root_path.clone(),
            ..Default::default()
        };
        let (graph, report) =
            fnscope_core::scan(&options, Path::new("."), chrono::Utc::now().to_rfc3339())?;
        let display_root = root_path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .unwrap_or(".")
            .to_owned();
        store.upsert_graph(&root_path, &display_root, "", "", &graph)?;
        store.upsert_scanned_schemas(&root_path, &report.schemas, &report.schema_links)?;
        let roots = crate::symbols::roots_from_store(&store)?;
        crate::symbols::relink_roots(&roots, &store)?;
        Ok(GenerateOutcome {
            plan,
            conflict: false,
        })
    })
    .await;
    let outcome = match outcome {
        Ok(Ok(outcome)) => outcome,
        Ok(Err(error)) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("generation failed: {error}"),
            )
        }
        Err(error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("generation task failed: {error}"),
            )
        }
    };
    if outcome.conflict {
        return error_response(
            StatusCode::CONFLICT,
            "every generated file is blocked; pass overwrite=true to replace unowned files"
                .to_owned(),
        );
    }
    if !dry_run {
        if let Err(message) = state.registry.refresh_from_store() {
            return error_response(StatusCode::INTERNAL_SERVER_ERROR, message);
        }
    }
    Json(outcome.plan).into_response()
}
