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

/// Resolves a directory to its stored blueprint and scope id.
pub(crate) async fn workspace_blueprint(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(query): axum::extract::Query<WorkspaceBlueprintQuery>,
) -> Response {
    let requested = query.path.trim().to_owned();
    if requested.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "path is required".to_owned());
    }
    let canonical = match PathBuf::from(&requested).canonicalize() {
        Ok(path) if path.is_dir() => path,
        _ => return error_response(StatusCode::NOT_FOUND, "project not found".to_owned()),
    };
    let key = match fnscope_store::canonical_root(&canonical) {
        Ok(key) => key,
        Err(_) => return error_response(StatusCode::NOT_FOUND, "project not found".to_owned()),
    };
    let Some(store) = state.registry.store() else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    let lookup = key.clone();
    let loaded = tokio::task::spawn_blocking(move || store.blueprint(Path::new(&lookup))).await;
    match loaded {
        Ok(Ok(Some(project))) => {
            let scope_id = state
                .registry
                .scopes()
                .into_iter()
                .find(|scope| scope.project_root.as_deref() == Some(key.as_str()))
                .map(|scope| scope.id)
                .unwrap_or_else(|| workspace::scope_id_for_root(&key));
            Json(json!({ "ok": true, "scopeId": scope_id, "project": project })).into_response()
        }
        Ok(Ok(None)) => error_response(StatusCode::NOT_FOUND, "project not found".to_owned()),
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

/// Longest a project delete waits for a cancelled turn to leave the loop.
pub(crate) const DELETE_CANCEL_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// Polls until no turn for `root` is live, or the bounded budget expires.
pub(crate) async fn wait_for_idle(
    runs: &agent::runs::AgentRuns,
    root: &str,
    budget: std::time::Duration,
) {
    let deadline = tokio::time::Instant::now() + budget;
    while runs.active_for_root(root) > 0 && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

/// Removes one scanned project from the store; source files are untouched.
pub(crate) async fn remove_scope(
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
        return error_response(
            StatusCode::BAD_REQUEST,
            "only scanned projects stored in the database can be removed".to_owned(),
        );
    };
    let Some(store) = state.registry.store() else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    // A live turn keeps stepping and writing; its own rescan would re-register the
    // project we are about to forget. Cancel first, then wait a bounded moment so
    // the loop observes the token before the rows disappear.
    let root_key = fnscope_store::canonical_root(&scope.scan_root).unwrap_or_default();
    state.turns.cancel_project(&session_scope_key(&scope));
    state.watcher_presence.forget_project(&scope.id);
    if !root_key.is_empty() {
        state.runs.cancel_root(&root_key);
        wait_for_idle(&state.runs, &root_key, DELETE_CANCEL_WAIT).await;
    }
    let root_key_for_cleanup = root_key.clone();
    let scope_id_for_cleanup = scope.id.clone();
    let store_for_ids = Arc::clone(&store);
    let (assistant_ids, agent_ids, snapshot_keys) = tokio::task::spawn_blocking(move || {
        let mut assistant_ids = store_for_ids
            .assistant_session_ids_for_scope(&root_key_for_cleanup)
            .unwrap_or_default();
        assistant_ids.extend(
            store_for_ids
                .assistant_session_ids_for_scope(&scope_id_for_cleanup)
                .unwrap_or_default(),
        );
        let mut agent_ids = Vec::new();
        for key in [&root_key_for_cleanup, &scope_id_for_cleanup] {
            if let Ok(rows) = store_for_ids.list_agent_sessions(key) {
                agent_ids.extend(rows.into_iter().map(|row| row.id));
            }
        }
        let mut snapshot_keys = store_for_ids
            .repl_snapshot_keys_for_project(&root_key_for_cleanup)
            .unwrap_or_default();
        snapshot_keys.extend(
            store_for_ids
                .repl_snapshot_keys_for_project(&scope_id_for_cleanup)
                .unwrap_or_default(),
        );
        (assistant_ids, agent_ids, snapshot_keys)
    })
    .await
    .unwrap_or_default();
    crate::agent::waits::cancel_wait_tasks_for_project(&root_key);
    crate::agent::waits::cancel_wait_tasks_for_project(&scope.id);
    crate::agent::subagents::cancel_worker_sessions(&agent_ids);
    // Spill folders are keyed by execution scope and those scope rows cascade
    // with the project, so remove them before forgetting it.
    crate::workspace::remove_project_spill(&store, &root);
    let terminal_root = PathBuf::from(&root);
    let removed = tokio::task::spawn_blocking(move || store.forget(Path::new(&root))).await;
    match removed {
        Ok(Ok(true)) => {
            let mut repl_sessions = assistant_ids;
            repl_sessions.extend(agent_ids.iter().cloned());
            crate::agent::code_repl::evict_sessions(&repl_sessions);
            crate::agent::code_repl::evict_snapshot_keys(&snapshot_keys);
            state.rescan.forget_scope(&id);
            state.terminal.remove_for_project(&id, &terminal_root);
            state.terminal.remove_for_scope(&id);
            state.terminal.remove_for_scope(&root_key);
            state
                .watcher_wakes
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .remove(&id);
            state.opencode.cleanup_project(&id);
            state.engines.cleanup_project(&id);
            Json(json!({ "ok": true, "removed": id })).into_response()
        }
        Ok(Ok(false)) => error_response(
            StatusCode::NOT_FOUND,
            "project is not in the store".to_owned(),
        ),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not remove project: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("remove task failed: {error}"),
        ),
    }
}
