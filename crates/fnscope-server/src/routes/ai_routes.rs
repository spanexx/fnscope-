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

/// Returns the effective AI settings with the key masked.
pub(crate) async fn ai_settings_get(
    State(state): State<Arc<AppState>>,
) -> Json<ai_settings::AiSettingsView> {
    Json(ai_view(&state))
}

/// Saves browser-entered settings and applies them without a restart.
pub(crate) async fn ai_settings_put(
    State(state): State<Arc<AppState>>,
    Json(update): Json<ai_settings::AiSettingsUpdate>,
) -> Response {
    if let Err(message) = ai_settings::validate_update(&update) {
        return error_response(StatusCode::BAD_REQUEST, message);
    }
    if let Err(message) = ai_settings::save(&state.ai_config_path, update) {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, message);
    }
    reload_ai(&state);
    Json(ai_view(&state)).into_response()
}

/// Removes the saved file, falling back to environment variables or defaults.
pub(crate) async fn ai_settings_delete(State(state): State<Arc<AppState>>) -> Response {
    if let Err(message) = ai_settings::clear(&state.ai_config_path) {
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, message);
    }
    reload_ai(&state);
    Json(ai_view(&state)).into_response()
}

/// Request payload for refreshing `/models` for a saved or draft provider profile.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProviderModelsRequest {
    /// Saved profile id whose stored URL/key serve as fallbacks when omitted.
    #[serde(default)]
    pub(crate) profile_id: Option<String>,
    /// Draft or explicit OpenAI-compatible base URL.
    #[serde(default)]
    pub(crate) base_url: Option<String>,
    /// Optional API key override; blank reuses the saved profile's key.
    #[serde(default)]
    pub(crate) api_key: Option<String>,
}

/// Response payload for `POST /api/ai/profiles/models`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProviderModelsResponse {
    pub(crate) ok: bool,
    pub(crate) models: Vec<agent::curated::ModelOption>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) profile: Option<ai_settings::ProviderProfileView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) error: Option<String>,
}

/// Lists all saved provider profiles with API keys masked.
pub(crate) async fn ai_profiles_list(State(state): State<Arc<AppState>>) -> Response {
    let view = ai_view(&state);
    Json(serde_json::json!({
        "profiles": view.profiles,
        "activeProfileId": view.active_profile_id,
    }))
    .into_response()
}

/// Creates a reusable provider profile in `ai.json`.
pub(crate) async fn ai_profile_create(
    State(state): State<Arc<AppState>>,
    Json(update): Json<ai_settings::ProviderProfileUpdate>,
) -> Response {
    if let Err(message) = ai_settings::validate_profile_update(&update) {
        return error_response(StatusCode::BAD_REQUEST, message);
    }
    match ai_settings::upsert_profile(&state.ai_config_path, None, update) {
        Ok((profile, should_reload)) => {
            if should_reload {
                reload_ai(&state);
            }
            (
                StatusCode::CREATED,
                Json(serde_json::json!({
                    "profile": profile,
                    "settings": ai_view(&state),
                })),
            )
                .into_response()
        }
        Err(message) => error_response(StatusCode::INTERNAL_SERVER_ERROR, message),
    }
}

/// Updates one saved provider profile, syncing live settings when it is active.
pub(crate) async fn ai_profile_update(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(update): Json<ai_settings::ProviderProfileUpdate>,
) -> Response {
    if let Err(message) = ai_settings::validate_profile_update(&update) {
        return error_response(StatusCode::BAD_REQUEST, message);
    }
    match ai_settings::upsert_profile(&state.ai_config_path, Some(&id), update) {
        Ok((profile, should_reload)) => {
            if should_reload {
                reload_ai(&state);
            }
            Json(serde_json::json!({
                "profile": profile,
                "settings": ai_view(&state),
            }))
            .into_response()
        }
        Err(message) if message.starts_with("unknown provider profile:") => {
            error_response(StatusCode::NOT_FOUND, message)
        }
        Err(message) => error_response(StatusCode::INTERNAL_SERVER_ERROR, message),
    }
}

/// Deletes one saved provider profile without erasing the active fallback config.
pub(crate) async fn ai_profile_delete(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    match ai_settings::delete_profile(&state.ai_config_path, &id) {
        Ok(_) => {
            reload_ai(&state);
            Json(ai_view(&state)).into_response()
        }
        Err(message) if message.starts_with("unknown provider profile:") => {
            error_response(StatusCode::NOT_FOUND, message)
        }
        Err(message) => error_response(StatusCode::INTERNAL_SERVER_ERROR, message),
    }
}

/// Activates a saved provider profile immediately without restarting the server.
pub(crate) async fn ai_profile_activate(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    body: Option<Json<ai_settings::ActivateProfileRequest>>,
) -> Response {
    let request = body.map(|Json(req)| req).unwrap_or_default();
    match ai_settings::activate_profile(&state.ai_config_path, &id, request) {
        Ok(_) => {
            reload_ai(&state);
            Json(ai_view(&state)).into_response()
        }
        Err(message) if message.starts_with("unknown provider profile:") => {
            error_response(StatusCode::NOT_FOUND, message)
        }
        Err(message) if message.starts_with("thinking must be") => {
            error_response(StatusCode::BAD_REQUEST, message)
        }
        Err(message) => error_response(StatusCode::INTERNAL_SERVER_ERROR, message),
    }
}

/// Fetches OpenAI-compatible `/models` for a saved or draft provider profile.
pub(crate) async fn ai_profile_models(
    State(state): State<Arc<AppState>>,
    Json(request): Json<ProviderModelsRequest>,
) -> Response {
    let (base_url, api_key) = match ai_settings::resolve_profile_endpoint(
        &state.ai_config_path,
        request.profile_id.as_deref(),
        request.base_url.as_deref(),
        request.api_key.as_deref(),
    ) {
        Ok(resolved) => resolved,
        Err(message) => return error_response(StatusCode::BAD_REQUEST, message),
    };
    let fetched = tokio::task::spawn_blocking(move || {
        agent::curated::fetch_provider_models(&base_url, api_key.as_deref(), Duration::from_secs(6))
    })
    .await;
    match fetched {
        Ok(Ok(models)) => {
            let saved_profile = if let Some(profile_id) = request
                .profile_id
                .as_deref()
                .map(str::trim)
                .filter(|id| !id.is_empty())
            {
                let ids: Vec<String> = models.iter().map(|entry| entry.id.clone()).collect();
                ai_settings::save_profile_models(&state.ai_config_path, profile_id, ids)
                    .ok()
                    .flatten()
            } else {
                None
            };
            Json(ProviderModelsResponse {
                ok: true,
                models,
                profile: saved_profile,
                error: None,
            })
            .into_response()
        }
        Ok(Err(message)) => (
            StatusCode::BAD_GATEWAY,
            Json(ProviderModelsResponse {
                ok: false,
                models: Vec::new(),
                profile: None,
                error: Some(message),
            }),
        )
            .into_response(),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("model fetch task failed: {error}"),
        ),
    }
}

/// Performs a tiny model request without any project source in the prompt.
pub(crate) async fn ai_test(State(state): State<Arc<AppState>>) -> Response {
    let backend = state
        .ai
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .backend
        .clone();
    let Some(backend) = backend else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(AiTestResponse {
                ok: false,
                message: None,
                error: Some("AI is not configured yet — save a URL and key first".to_owned()),
                latency_ms: 0.0,
            }),
        )
            .into_response();
    };
    let started = Instant::now();
    let system = "You are a connection test. Reply with the single word OK.";
    let answered =
        tokio::task::spawn_blocking(move || backend.answer(system, &[], "Reply with OK.", None))
            .await;
    let latency_ms = started.elapsed().as_secs_f64() * 1000.0;
    match answered {
        Ok(Ok(message)) => Json(AiTestResponse {
            ok: true,
            message: Some(message),
            error: None,
            latency_ms,
        })
        .into_response(),
        Ok(Err(message)) => (
            StatusCode::BAD_GATEWAY,
            Json(AiTestResponse {
                ok: false,
                message: None,
                error: Some(message),
                latency_ms,
            }),
        )
            .into_response(),
        Err(error) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(AiTestResponse {
                ok: false,
                message: None,
                error: Some(format!("AI test task failed: {error}")),
                latency_ms,
            }),
        )
            .into_response(),
    }
}

/// Replaces the runtime after a settings write.
pub(crate) fn reload_ai(state: &AppState) {
    let runtime = load_ai_runtime(&state.ai_config_path);
    state
        .engines
        .apply_preference(&runtime.settings.agent_runtime);
    state.opencode.apply_tool_mode(&runtime.settings.tool_mode);
    *state
        .ai
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = runtime;
}

/// Builds the masked settings view from runtime state.
pub(crate) fn ai_view(state: &AppState) -> ai_settings::AiSettingsView {
    let (mut view, settings) = {
        let runtime = state
            .ai
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        (
            runtime.settings.view(runtime.error.clone()),
            runtime.settings.clone(),
        )
    };
    view.context_window = crate::assistant_compaction::context_window_for_state(state, &settings);
    let opencode = state.opencode.status();
    let engines = state.engines.list();
    view.agent_runtime = engines.active;
    view.agent_runtime_preference = engines.preference;
    view.tool_mode = state.opencode.tool_mode();
    view.tool_mode_env_override = state.opencode.tool_mode_env_override().is_some();
    view.opencode_model_env_override = state.opencode.model_env_override();
    let (cli_available, cli_binary, cli_reason) = agent::opencode::fnscope_cli_status();
    view.cli_available = cli_available;
    view.cli_binary = cli_binary;
    view.cli_reason = cli_reason;
    view.opencode_available = opencode.available;
    view.opencode_binary = opencode.binary;
    view.opencode_reason = opencode.reason;
    view
}

/// Result of a connection test.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AiTestResponse {
    /// True when the model answered.
    pub(crate) ok: bool,
    /// Model reply when `ok`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) message: Option<String>,
    /// Readable failure when not `ok`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) error: Option<String>,
    /// Wall-clock duration of the test request.
    pub(crate) latency_ms: f64,
}
