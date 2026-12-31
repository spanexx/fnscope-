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

/// Lists installed agent engines and the active selection.
pub(crate) async fn agent_engines(
    State(state): State<Arc<AppState>>,
) -> Json<agent::engine::EngineListResponse> {
    state.engines.refresh_manifests();
    Json(state.engines.list())
}

/// GET /api/agent/catalog - curated agent catalog, provider models and thinking variants.
pub(crate) async fn agent_catalog(
    State(state): State<Arc<AppState>>,
) -> Json<agent::curated::AgentCatalogResponse> {
    state.engines.refresh_manifests();
    let settings = snapshot_settings(&state);
    let api_key = settings.request_key();
    let fallback_model = settings.model.clone();
    let fetch_base = if settings.configured() {
        settings.base_url.clone()
    } else {
        String::new()
    };
    let provider_catalog = state.opencode.provider_catalog();
    let fallback_for_error = fallback_model.clone();
    let fallback_source = settings.model_source.clone();
    let manager = Arc::clone(&state.opencode);
    let mut models = tokio::task::spawn_blocking(move || {
        let cli_models = manager.catalog_models();
        agent::curated::model_options(
            &fetch_base,
            api_key.as_deref(),
            &fallback_model,
            provider_catalog.as_ref(),
            &cli_models,
            &fallback_source,
        )
    })
    .await
    .unwrap_or_else(|_| {
        vec![agent::curated::ModelOption {
            id: fallback_for_error.clone(),
            label: fallback_for_error.clone(),
            provider: "Provider".to_owned(),
            source: "provider".to_owned(),
            free: false,
            vision: crate::ai_settings::is_vision_model(&fallback_for_error),
            thinking: Vec::new(),
            context_window: None,
        }]
    });
    // Include saved models from the active profile so offline/custom endpoints
    // remain selectable inside the picker.
    if let Some(active) = settings
        .profiles
        .iter()
        .find(|profile| profile.id == settings.active_profile_id)
    {
        for saved_model in &active.models {
            let trimmed = saved_model.trim();
            if trimmed.is_empty() || models.iter().any(|entry| entry.id == trimmed) {
                continue;
            }
            models.push(agent::curated::ModelOption {
                id: trimmed.to_owned(),
                label: trimmed.to_owned(),
                provider: active.name.clone(),
                source: "provider".to_owned(),
                free: false,
                vision: crate::ai_settings::is_vision_model(trimmed),
                thinking: Vec::new(),
                context_window: active
                    .context_window
                    .filter(|window| *window > 0)
                    .map(|window| window as usize),
            });
        }
    }
    Json(agent::curated::response(&state.engines, &settings, models))
}

/// Clones the effective AI settings for catalog assembly without holding the lock.
pub(crate) fn snapshot_settings(state: &AppState) -> ai_settings::AiSettings {
    let ai = state
        .ai
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    ai.settings.clone()
}

/// Request body for the automatic MCP-vs-CLI A/B runner.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AgentAbRequest {
    /// External engine adapter id; defaults to the active engine.
    #[serde(default)]
    pub(crate) engine_id: Option<String>,
    /// Prompt sent to both arms.
    pub(crate) question: String,
    /// Rendered project context sent to both arms.
    #[serde(default)]
    pub(crate) context: String,
    /// `plan` or `build`; defaults to `build`.
    #[serde(default)]
    pub(crate) mode: Option<String>,
    /// `full` or `limited`; defaults to `full`.
    #[serde(default)]
    pub(crate) access: Option<String>,
    /// Optional fixture directory copied into each arm's isolated root.
    #[serde(default)]
    pub(crate) fixture_root: Option<String>,
}

/// POST /api/agent/ab - run the same prompt through MCP and CLI external-engine arms.
pub(crate) async fn agent_ab(
    State(state): State<Arc<AppState>>,
    Json(request): Json<AgentAbRequest>,
) -> Response {
    let question = match assistant::normalize_question(&request.question) {
        Ok(question) => question,
        Err(message) => return assistant_error(StatusCode::BAD_REQUEST, message),
    };
    let engine_id = request
        .engine_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| state.engines.active_id());
    if engine_id == "builtin" || engine_id == "opencode" {
        return assistant_error(
            StatusCode::BAD_REQUEST,
            "A/B runner compares external engine adapters; configure an external engines/*.json manifest"
                .to_owned(),
        );
    }
    let mode = match request.mode.as_deref().map(str::trim).unwrap_or("") {
        "" | "build" => "build",
        "plan" => "plan",
        other => {
            return assistant_error(
                StatusCode::BAD_REQUEST,
                format!("unknown agent mode: {other}"),
            )
        }
    };
    let access = match request.access.as_deref().map(str::trim).unwrap_or("") {
        "" | "full" => "full",
        "limited" => "limited",
        other => {
            return assistant_error(
                StatusCode::BAD_REQUEST,
                format!("unknown access level: {other}"),
            )
        }
    };
    let fixture_root = request
        .fixture_root
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    if let Some(path) = fixture_root.as_ref() {
        if !path.is_dir() {
            return assistant_error(
                StatusCode::BAD_REQUEST,
                format!("fixtureRoot is not a directory: {}", path.display()),
            );
        }
    }
    let ab_request = agent::ab::AbRequest {
        engine_id,
        question,
        context: request.context,
        mode: mode.to_owned(),
        access: access.to_owned(),
        mcp_base_url: format!("http://127.0.0.1:{}", state.bind.port()),
        fixture_root,
    };
    let registry = Arc::clone(&state.engines);
    let ran = tokio::task::spawn_blocking(move || agent::ab::run_ab(&registry, &ab_request)).await;
    match ran {
        Ok(Ok(report)) => Json(report).into_response(),
        Ok(Err(error)) => {
            assistant_error(StatusCode::BAD_REQUEST, format!("A/B run failed: {error}"))
        }
        Err(error) => assistant_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("A/B task failed: {error}"),
        ),
    }
}

/// Optional body for the one-click engine installer.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AgentEngineInstallRequest {
    /// Engine id to install; currently only `opencode`.
    #[serde(default)]
    pub(crate) engine: Option<String>,
}

/// POST /api/agent/engines/opencode/install - provision the pinned OpenCode binary.
pub(crate) async fn agent_engine_install(
    State(state): State<Arc<AppState>>,
    Json(request): Json<AgentEngineInstallRequest>,
) -> Response {
    if let Some(engine) = request
        .engine
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if engine != "opencode" {
            return error_response(
                StatusCode::NOT_FOUND,
                format!("unknown installable engine: {engine}"),
            );
        }
    }
    let engines_dir = state.engines.engines_dir().to_path_buf();
    let installed =
        tokio::task::spawn_blocking(move || agent::opencode::install_opencode(&engines_dir)).await;
    match installed {
        Ok(Ok(path)) => {
            state.opencode.register_binary(path);
            state.engines.refresh_manifests();
            Json(state.engines.list()).into_response()
        }
        Ok(Err(error)) => error_response(
            StatusCode::BAD_GATEWAY,
            format!("could not install OpenCode: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("OpenCode install task failed: {error}"),
        ),
    }
}

/// GET /api/scopes/{id}/assistant/engine - active engine + mapped external session ids.
pub(crate) async fn scoped_assistant_engine(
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
        return unknown_scope(&id);
    };
    let list = state.engines.list();
    let active = list.active;
    let descriptor = list
        .engines
        .iter()
        .find(|engine| engine.id == active)
        .cloned();
    let key = session_scope_key(&scope);
    let active_for_task = active.clone();
    let snapshot = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        let Some(session) = store.get_assistant_session(&key)? else {
            return Ok(json!({
                "assistantSessionId": null,
                "engineId": active_for_task,
                "engine": descriptor,
                "session": null,
                "sessions": [],
            }));
        };
        let bindings = store.list_engine_sessions(&session.id)?;
        let sessions: Vec<Value> = bindings
            .iter()
            .map(|binding| {
                json!({
                    "engineId": binding.engine_id,
                    "externalSessionId": binding.external_session_id,
                    "directory": binding.directory,
                    "updatedAt": binding.updated_at,
                })
            })
            .collect();
        let active_binding = bindings
            .iter()
            .find(|binding| binding.engine_id == active_for_task)
            .map(|binding| {
                json!({
                    "engineId": binding.engine_id,
                    "externalSessionId": binding.external_session_id,
                    "directory": binding.directory,
                    "updatedAt": binding.updated_at,
                })
            });
        Ok(json!({
            "assistantSessionId": session.id,
            "engineId": active_for_task,
            "engine": descriptor,
            "session": active_binding,
            "sessions": sessions,
        }))
    })
    .await;
    match snapshot {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(error)) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("could not load engine session: {error}"),
        ),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("engine session task failed: {error}"),
        ),
    }
}
