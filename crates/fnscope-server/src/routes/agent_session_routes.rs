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

/// Query for the per-scope event projection.
#[derive(Deserialize)]
pub(crate) struct ScopeEventsQuery {
    /// Return events with a seq greater than this; 0 returns all.
    #[serde(default)]
    pub(crate) after: i64,
}

/// GET /api/scopes/{id}/assistant/scopes/{scope_id}/events - live or projected rows.
pub(crate) async fn scoped_agent_scope_events(
    State(state): State<Arc<AppState>>,
    AxumPath((id, scope_id)): AxumPath<(String, String)>,
    Query(query): Query<ScopeEventsQuery>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let scope_id = scope_id.trim().to_owned();
    if scope_id.len() > 80 || !scope_id.starts_with('s') || scope_id.contains('/') {
        return error_response(StatusCode::BAD_REQUEST, "invalid scope id".to_owned());
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return unknown_scope(&id);
    };
    let key = session_scope_key(&scope);
    let after = query.after.max(0);
    let loaded = tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
        let Some(session) = store.get_assistant_session(&key)? else {
            return Ok(agent::store::ScopeEventsResponse {
                scope_id,
                turn_id: None,
                projected: false,
                events: Vec::new(),
                scope: None,
            });
        };
        let mut payload = agent::store::load_scope_events(&store, &session.id, &scope_id, after)?;
        if let Ok(Some(turn)) = store.turn_for_scope(&session.id, &scope_id) {
            payload.turn_id = Some(turn.id);
        }
        Ok(payload)
    })
    .await;
    match loaded {
        Ok(Ok(payload)) => Json(payload).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not load scope events: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("scope event task failed: {error}"),
        ),
    }
}

/// One session row as the browser consumes it.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AgentSessionView {
    pub(crate) id: String,
    pub(crate) project_scope_id: String,
    pub(crate) session_kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) parent_session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) parent_action_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) owner_key: Option<String>,
    pub(crate) engine_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) external_session_id: Option<String>,
    pub(crate) event_scope_id: String,
    pub(crate) label: String,
    pub(crate) interaction_mode: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) thinking: Option<String>,
    pub(crate) status: String,
    pub(crate) created_at: String,
    pub(crate) updated_at: String,
}

impl From<fnscope_store::AgentSession> for AgentSessionView {
    fn from(session: fnscope_store::AgentSession) -> Self {
        Self {
            id: session.id,
            project_scope_id: session.project_scope_id,
            session_kind: session.session_kind,
            parent_session_id: session.parent_session_id,
            parent_action_id: session.parent_action_id,
            owner_key: session.owner_key,
            engine_id: session.engine_id,
            external_session_id: session.external_session_id,
            event_scope_id: session.event_scope_id,
            label: session.label,
            interaction_mode: session.interaction_mode,
            model: session.model,
            thinking: session.thinking,
            status: session.status,
            created_at: session.created_at,
            updated_at: session.updated_at,
        }
    }
}

/// GET /api/scopes/{id}/sessions - the project's session tree.
pub(crate) async fn scoped_agent_sessions(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return Json(json!({ "sessions": [] })).into_response();
    };
    let project_scope = scope.id.clone();
    let listed =
        tokio::task::spawn_blocking(move || store.list_agent_sessions(&project_scope)).await;
    match listed {
        Ok(Ok(sessions)) => {
            let sessions: Vec<AgentSessionView> =
                sessions.into_iter().map(AgentSessionView::from).collect();
            Json(json!({ "sessions": sessions })).into_response()
        }
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not list sessions: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("session list task failed: {error}"),
        ),
    }
}

/// Query for one session's event projection.
#[derive(Deserialize)]
pub(crate) struct SessionEventsQuery {
    /// Return events with a seq greater than this; 0 returns all.
    #[serde(default)]
    pub(crate) after: i64,
    /// Optional archived Execution Scope id (`s2`); defaults to the session's latest.
    #[serde(default, rename = "scopeId", alias = "scope_id")]
    pub(crate) scope_id: Option<String>,
}

/// GET /api/scopes/{id}/sessions/{session_id}/events - one session's event rows.
///
/// The optional `scopeId` query picks an earlier archived turn scope in the same
/// owner session so the watcher transcript can attach every turn's real trace.
pub(crate) async fn scoped_agent_session_events(
    State(state): State<Arc<AppState>>,
    AxumPath((id, session_id)): AxumPath<(String, String)>,
    Query(query): Query<SessionEventsQuery>,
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
    let requested_scope = match query.scope_id {
        Some(raw) => {
            let candidate = raw.trim().to_owned();
            if candidate.len() > 80 || !candidate.starts_with('s') || candidate.contains('/') {
                return error_response(StatusCode::BAD_REQUEST, "invalid scope id".to_owned());
            }
            Some(candidate)
        }
        None => None,
    };
    let key = session_scope_key(&scope);
    let project_scope = scope.id.clone();
    let session_id = session_id.trim().to_owned();
    let after = query.after.max(0);
    let loaded = tokio::task::spawn_blocking(
        move || -> anyhow::Result<agent::store::ScopeEventsResponse> {
            let Some(target) = store.get_agent_session(&project_scope, &session_id)? else {
                anyhow::bail!("unknown session: {session_id}");
            };
            // Each owner has its own assistant conversation; watcher and builtin
            // subagent rows resolve by owner. OpenCode child rows share the parent
            // main assistant archive and carry only their child event scope, so
            // fall back to the main session instead of returning 404.
            let owner = target.owner_key.as_deref().unwrap_or("main");
            let mut session = if owner == "main" {
                store.get_assistant_session(&key)?
            } else {
                store.get_assistant_session_for_owner(&key, owner)?
            };
            if session.is_none() && target.session_kind == "subagent" {
                session = store.get_assistant_session(&key)?;
            }
            let Some(session) = session else {
                anyhow::bail!("no assistant session for owner: {owner}");
            };
            let scope_id = requested_scope
                .as_deref()
                .unwrap_or(&target.event_scope_id)
                .to_owned();
            let mut payload =
                agent::store::load_scope_events(&store, &session.id, &scope_id, after)?;
            if let Ok(Some(turn)) = store.turn_for_scope(&session.id, &scope_id) {
                payload.turn_id = Some(turn.id);
            }
            Ok(payload)
        },
    )
    .await;
    match loaded {
        Ok(Ok(payload)) => Json(payload).into_response(),
        Ok(Err(error)) => error_response(StatusCode::NOT_FOUND, error.to_string()),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("session event task failed: {error}"),
        ),
    }
}

/// GET /api/scopes/{id}/assistant/scopes/{scope_id}/trace - persisted agent diagnostics.
pub(crate) async fn scoped_agent_scope_trace(
    State(state): State<Arc<AppState>>,
    AxumPath((id, scope_id)): AxumPath<(String, String)>,
    Query(query): Query<ScopeEventsQuery>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let scope_id = scope_id.trim().to_owned();
    if scope_id.len() > 80 || !scope_id.starts_with('s') || scope_id.contains('/') {
        return error_response(StatusCode::BAD_REQUEST, "invalid scope id".to_owned());
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let Some(store) = state.registry.store() else {
        return unknown_scope(&id);
    };
    let key = session_scope_key(&scope);
    let after = query.after.max(0);
    let loaded = tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
        let Some(session) = store.get_assistant_session(&key)? else {
            return Ok(agent::trace::ScopeTraceResponse {
                scope_id,
                entries: Vec::new(),
            });
        };
        agent::trace::load_scope_trace(&store, &session.id, &scope_id, after)
    })
    .await;
    match loaded {
        Ok(Ok(payload)) => Json(payload).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not load scope trace: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("scope trace task failed: {error}"),
        ),
    }
}

/// Optional scope filter for the live agent stream.
#[derive(Deserialize)]
pub(crate) struct AgentStreamQuery {
    #[serde(rename = "scopeId", default)]
    pub(crate) scope_id: Option<String>,
}

/// GET /api/scopes/{id}/assistant/stream - live persisted agent events.
pub(crate) async fn scoped_agent_stream(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Query(query): Query<AgentStreamQuery>,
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
    let session_id = match store.get_or_create_assistant_session(&session_scope_key(&scope)) {
        Ok(session) => session.id,
        Err(error) => {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("could not resolve the stream session: {error}"),
            )
        }
    };
    let filter = query.scope_id.map(|value| value.trim().to_owned());
    let receiver = agent::stream::subscribe();
    // The guard lives inside the stream closure: it counts only for this
    // assistant session while the response is actually open, so approval
    // prompts know whether a UI attached to this session can answer them.
    let client = agent::stream::attach_sse_client(&session_id);
    let stream = BroadcastStream::new(receiver).filter_map(move |item| {
        let _attached = &client;
        match item {
            Ok(event) => {
                // Frames are namespaced by assistant session: two projects reusing `s2`
                // must never see each other's scopes or approvals.
                if event.session_id != session_id {
                    return None;
                }
                if let Some(filter) = filter.as_deref() {
                    if event.scope_id != filter {
                        return None;
                    }
                }
                let data = serde_json::to_string(&event).ok()?;
                Some(Ok::<Event, Infallible>(
                    Event::default().event("agent").data(data),
                ))
            }
            Err(BroadcastStreamRecvError::Lagged(missed)) => Some(Ok::<Event, Infallible>(
                Event::default()
                    .event("gap")
                    .data(json!({ "missed": missed }).to_string()),
            )),
        }
    });
    Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response()
}

/// GET /api/scopes/{id}/events - live graph revision events for one scope.
pub(crate) async fn scoped_graph_events(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if !is_valid_scope_id(&id) {
        return unknown_scope(&id);
    }
    let Some(scope) = state.registry.scope(&id) else {
        return unknown_scope(&id);
    };
    let receiver = state.rescan.subscribe(&scope.id);
    let stream = BroadcastStream::new(receiver).filter_map(|item| match item {
        Ok(event) => {
            let data = serde_json::to_string(&event).ok()?;
            Some(Ok::<Event, Infallible>(
                Event::default().event("graph").data(data),
            ))
        }
        // The change list is re-hydrated by the client, so a lagged frame is safe to drop.
        Err(BroadcastStreamRecvError::Lagged(_)) => None,
    });
    Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response()
}
