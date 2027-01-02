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

/// POST /api/scopes/{id}/watchers/{watcher_id}/run - run checks and wake the watcher.
pub(crate) async fn scoped_watcher_run(
    State(state): State<Arc<AppState>>,
    AxumPath((id, watcher_id)): AxumPath<(String, String)>,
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
    let profile = match store.get_watcher_profile(&watcher_id) {
        Ok(Some(profile)) => profile,
        Ok(None) => {
            return error_response(
                StatusCode::NOT_FOUND,
                format!("unknown watcher: {watcher_id}"),
            )
        }
        Err(error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("could not load the watcher: {error}"),
            )
        }
    };
    // A manual run cancels its own pending countdown first so a stale prompt
    // cannot race the fresh verdict, and works regardless of project enablement.
    state.watcher_presence.cancel(&scope.id, &watcher_id);
    let _ = store.finish_watcher_claims_for_source(
        &scope.id,
        &watcher_id,
        "cancelled",
        "manual watcher check cancelled pending countdown",
    );
    match run_watcher_wake(&state, &scope, &profile, watchers::WatcherTrigger::Manual).await {
        Ok(run) => {
            // A fresh manual run replaces any stale stop or cancellation notice.
            state.watcher_presence.clear_stop(&scope.id, &watcher_id);
            Json(run).into_response()
        }
        Err(message) => error_response(StatusCode::INTERNAL_SERVER_ERROR, message),
    }
}

/// POST /api/scopes/{id}/watchers/{watcher_id}/reset - forget the mapped session.
pub(crate) async fn scoped_watcher_reset(
    State(state): State<Arc<AppState>>,
    AxumPath((id, watcher_id)): AxumPath<(String, String)>,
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
    let project_scope = scope.id.clone();
    let session_scope = crate::session_scope_key(&scope);
    let owner = watchers::session_owner(&watcher_id);
    state.watcher_presence.cancel(&scope.id, &watcher_id);
    state.watcher_presence.clear_stop(&scope.id, &watcher_id);
    let _ = store.finish_watcher_claims_for_source(
        &scope.id,
        &watcher_id,
        "cancelled",
        "watcher session reset",
    );
    crate::agent::waits::cancel_wait_tasks_for_owner(&session_scope, &owner);
    let watcher_session = store
        .get_assistant_session_for_owner(&session_scope, &owner)
        .ok()
        .flatten();
    let mut agent_ids = Vec::new();
    if let Some(session) = watcher_session.as_ref() {
        for scope_key in [&project_scope, &session_scope] {
            for id in
                crate::agent::subagents::descendant_session_ids(&store, scope_key, &session.id)
            {
                if !agent_ids.contains(&id) {
                    agent_ids.push(id);
                }
            }
        }
    }
    if let Some(session) = watcher_session.as_ref() {
        crate::agent::waits::cancel_wait_tasks_for_session(&session.id);
    }
    crate::agent::subagents::cancel_worker_sessions(&agent_ids);
    let memory_session_id = watcher_session.as_ref().map(|session| session.id.clone());
    match tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
        store.reset_watcher_scope_state(&project_scope, &watcher_id)?;
        let session = store.get_assistant_session_for_owner(&session_scope, &owner)?;
        // Reset forgets the persistent watcher conversation itself, not only its pointer.
        store.delete_assistant_session_for_owner(&session_scope, &owner)?;
        if let Some(session) = session {
            crate::agent::code_repl::evict_session(&session.id);
        }
        // The session tree row is mapped to the same owner, so it goes too.
        store.delete_agent_session_by_owner(&project_scope, &owner)?;
        Ok(())
    })
    .await
    {
        Ok(Ok(())) => {
            let mut repl_sessions = agent_ids;
            if let Some(session_id) = memory_session_id {
                repl_sessions.push(session_id);
            }
            crate::agent::code_repl::evict_sessions(&repl_sessions);
            Json(json!({ "ok": true })).into_response()
        }
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not reset the watcher session: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("watcher reset task failed: {error}"),
        ),
    }
}
