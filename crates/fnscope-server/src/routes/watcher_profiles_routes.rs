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

/// GET /api/watchers - every watcher profile.
pub(crate) async fn watcher_profiles(State(state): State<Arc<AppState>>) -> Response {
    let Some(store) = state.registry.store() else {
        return Json(json!({ "watchers": [] })).into_response();
    };
    match tokio::task::spawn_blocking(move || store.list_watcher_profiles()).await {
        Ok(Ok(profiles)) => {
            let watchers: Vec<Value> = profiles.iter().map(watchers::profile_view).collect();
            Json(json!({ "watchers": watchers })).into_response()
        }
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not list watchers: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("watcher list task failed: {error}"),
        ),
    }
}

/// Keeps a watcher mode inside the documented set.
pub(crate) fn watcher_mode(value: Option<&str>) -> Result<String, String> {
    match value.map(str::trim).unwrap_or("") {
        "" | "nudge" => Ok("nudge".to_owned()),
        "auto_continue" => Ok("auto_continue".to_owned()),
        "audit_only" => Ok("audit_only".to_owned()),
        other => Err(format!("unknown watcher mode: {other}")),
    }
}

/// POST /api/watchers - create one watcher profile.
pub(crate) async fn watcher_profile_create(
    State(state): State<Arc<AppState>>,
    Json(body): Json<watchers::WatcherProfileBody>,
) -> Response {
    let Some(store) = state.registry.store() else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    let name = body.name.as_deref().map(str::trim).unwrap_or("");
    if name.is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "name is required".to_owned());
    }
    let mode = match watcher_mode(body.mode.as_deref()) {
        Ok(mode) => mode,
        Err(message) => return error_response(StatusCode::BAD_REQUEST, message),
    };
    let now = chrono::Utc::now().to_rfc3339();
    let profile = fnscope_store::WatcherProfile {
        id: String::new(),
        name: name.to_owned(),
        enabled: true,
        engine_id: body.engine_id.unwrap_or_default().trim().to_owned(),
        model: body.model.filter(|value| !value.trim().is_empty()),
        thinking: body.thinking.filter(|value| !value.trim().is_empty()),
        instructions: body.instructions.unwrap_or_default(),
        allowed_tools_json: watchers::tools_json(body.allowed_tools.as_deref()),
        mode,
        countdown_seconds: body.countdown_seconds.unwrap_or(20).clamp(5, 3600),
        presence_aware: body.presence_aware.unwrap_or(true),
        max_consecutive_turns: body.max_consecutive_turns.unwrap_or(5).clamp(1, 50),
        session_policy: "persistent".to_owned(),
        created_at: now.clone(),
        updated_at: now,
    };
    match tokio::task::spawn_blocking(move || store.create_watcher_profile(&profile)).await {
        Ok(Ok(stored)) => Json(watchers::profile_view(&stored)).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not create the watcher: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("watcher create task failed: {error}"),
        ),
    }
}

/// PUT /api/watchers/{id} - update one watcher profile.
pub(crate) async fn watcher_profile_update(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<watchers::WatcherProfileBody>,
) -> Response {
    let Some(store) = state.registry.store() else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    let mode = match body.mode.as_deref() {
        Some(value) if value.trim().is_empty() => {
            return error_response(
                StatusCode::BAD_REQUEST,
                "watcher mode must not be blank".to_owned(),
            )
        }
        Some(value) => match watcher_mode(Some(value)) {
            Ok(mode) => Some(mode),
            Err(message) => return error_response(StatusCode::BAD_REQUEST, message),
        },
        None => None,
    };
    let name = body.name.as_deref().map(str::trim).map(str::to_owned);
    let engine = body.engine_id.as_deref().map(str::trim).map(str::to_owned);
    // A present-but-empty override is explicit: the store clears it back to
    // the assistant model. Absent stays absent so partial updates keep it.
    let model = body.model.map(|value| value.trim().to_owned());
    let thinking = body.thinking.map(|value| value.trim().to_owned());
    let instructions = body.instructions;
    let tools = body
        .allowed_tools
        .as_deref()
        .map(|tools| watchers::tools_json(Some(tools)));
    let countdown = body.countdown_seconds.map(|value| value.clamp(5, 3600));
    let max_turns = body.max_consecutive_turns.map(|value| value.clamp(1, 50));
    let presence_aware = body.presence_aware;
    let updated = tokio::task::spawn_blocking(move || {
        store.update_watcher_profile(
            &id,
            name.as_deref(),
            None,
            engine.as_deref(),
            model.as_deref(),
            thinking.as_deref(),
            instructions.as_deref(),
            tools.as_deref(),
            mode.as_deref(),
            countdown,
            presence_aware,
            max_turns,
        )
    })
    .await;
    match updated {
        Ok(Ok(())) => Json(json!({ "ok": true })).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not update the watcher: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("watcher update task failed: {error}"),
        ),
    }
}

/// DELETE /api/watchers/{id} - remove one watcher profile.
pub(crate) async fn watcher_profile_delete(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let Some(store) = state.registry.store() else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    match tokio::task::spawn_blocking(move || store.delete_watcher_profile(&id)).await {
        Ok(Ok(())) => Json(json!({ "ok": true })).into_response(),
        Ok(Err(error)) => {
            let status = if error.to_string().contains("built-in watcher profile") {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            error_response(status, format!("could not delete the watcher: {error}"))
        }
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("watcher delete task failed: {error}"),
        ),
    }
}

/// GET /api/scopes/{id}/watchers - profiles joined with this project's state.
pub(crate) async fn scoped_watchers(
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
        return Json(json!({ "watchers": [] })).into_response();
    };
    let presence_key = scope.id.clone();
    let project_scope = scope.id.clone();
    let listed = tokio::task::spawn_blocking(move || -> anyhow::Result<Vec<Value>> {
        let profiles = store.list_watcher_profiles()?;
        let states = store.list_watcher_scope_states(&project_scope)?;
        let claims = store.list_watcher_claims(&project_scope, 50)?;
        let active = |watcher_id: &str| {
            claims.iter().find(|claim| {
                claim.source_watcher_id == watcher_id
                    && matches!(
                        claim.status.as_str(),
                        "proposed" | "scheduled" | "dispatching" | "running"
                    )
            })
        };
        Ok(profiles
            .iter()
            .map(|profile| {
                let state = states.iter().find(|state| state.watcher_id == profile.id);
                let mut view = watchers::scope_watcher_view(profile, state);
                if let Some(claim) = active(&profile.id) {
                    view["claim"] = json!(claim);
                }
                view
            })
            .collect())
    })
    .await;
    match listed {
        Ok(Ok(mut rows)) => {
            let (countdowns, stops) = state.watcher_presence.snapshot(&presence_key);
            for row in &mut rows {
                let Some(id) = row
                    .get("profile")
                    .and_then(|profile| profile.get("id"))
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                else {
                    continue;
                };
                if let Some(countdown) = countdowns.get(&id) {
                    row["countdown"] = json!(countdown);
                }
                if let Some(stop) = stops.get(&id) {
                    row["stop"] = json!(stop);
                }
            }
            Json(json!({ "watchers": rows })).into_response()
        }
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not list project watchers: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("watcher scope task failed: {error}"),
        ),
    }
}

/// Body of the enable route.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WatcherEnableBody {
    /// Whether this watcher runs on this project.
    #[serde(default)]
    enabled: bool,
}

/// POST /api/scopes/{id}/watchers/{watcher_id}/enable - per-project switch.
pub(crate) async fn scoped_watcher_enable(
    State(state): State<Arc<AppState>>,
    AxumPath((id, watcher_id)): AxumPath<(String, String)>,
    Json(body): Json<WatcherEnableBody>,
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
    let enabled = body.enabled;
    if !enabled {
        if state.watcher_presence.cancel(&scope.id, &watcher_id) {
            state.watcher_presence.record_stop(
                &scope.id,
                &watcher_id,
                "disabled",
                "Auto-continue stopped: the watcher was disabled for this project.",
            );
        }
        let _ = store.finish_watcher_claims_for_source(
            &scope.id,
            &watcher_id,
            "cancelled",
            "watcher disabled for this project",
        );
    }
    match tokio::task::spawn_blocking(move || {
        store.set_watcher_scope_enabled(&project_scope, &watcher_id, enabled)
    })
    .await
    {
        Ok(Ok(())) => Json(json!({ "ok": true, "enabled": enabled })).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not toggle the watcher: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("watcher toggle task failed: {error}"),
        ),
    }
}
