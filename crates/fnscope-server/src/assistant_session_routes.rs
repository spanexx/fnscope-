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

/// Query for the global session route; `scopeId` is the canonical project root.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AssistantSessionQuery {
    /// Scope selector; required.
    #[serde(default)]
    pub(crate) scope_id: String,
}

/// Resolves the canonical root (or registry id) named by the session query.
pub(crate) fn find_session_scope(state: &AppState, requested: &str) -> Option<ScopeConfig> {
    state
        .registry
        .scopes()
        .into_iter()
        .find(|scope| scope.project_root.as_deref() == Some(requested) || scope.id == requested)
}

/// GET /api/assistant/session — hydrates the drawer from the archive.
pub(crate) async fn assistant_session(
    State(state): State<Arc<AppState>>,
    Query(query): Query<AssistantSessionQuery>,
) -> Response {
    let requested = query.scope_id.trim();
    if requested.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "scopeId is required".to_owned());
    }
    let Some(scope) = find_session_scope(&state, requested) else {
        return unknown_scope(requested);
    };
    session::session_response(&state, &scope, false).await
}

/// POST /api/assistant/session/reset — Clear Working Focus for one scope.
pub(crate) async fn assistant_session_reset(
    State(state): State<Arc<AppState>>,
    Query(query): Query<AssistantSessionQuery>,
) -> Response {
    let requested = query.scope_id.trim();
    if requested.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "scopeId is required".to_owned());
    }
    let Some(scope) = find_session_scope(&state, requested) else {
        return unknown_scope(requested);
    };
    session::session_response(&state, &scope, true).await
}

/// GET /api/scopes/{id}/assistant/session — alias using the registry id.
pub(crate) async fn scoped_assistant_session(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    session::session_response(&state, &scope, false).await
}
