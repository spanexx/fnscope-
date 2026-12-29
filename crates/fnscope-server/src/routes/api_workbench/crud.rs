//! CRUD handlers for saved endpoints, scenarios and auth profiles.
//! Secrets are write-only from the browser: responses carry `secretSet` only.

use std::path::Path;

use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use fnscope_store::{ApiEndpoint, ApiScenario, AuthProfile};
use serde_json::{json, Value};
use std::sync::Arc;

use crate::{error_response, AppState};

use super::workbench_scope;

fn bad_request(message: impl Into<String>) -> Response {
    error_response(StatusCode::BAD_REQUEST, message.into())
}

fn internal(label: &str, error: impl std::fmt::Display) -> Response {
    error_response(
        StatusCode::INTERNAL_SERVER_ERROR,
        format!("{label}: {error}"),
    )
}

fn parse_endpoint(body: Value, id_override: Option<String>) -> Result<ApiEndpoint, String> {
    let mut endpoint: ApiEndpoint =
        serde_json::from_value(body).map_err(|error| format!("invalid endpoint: {error}"))?;
    if let Some(id) = id_override {
        endpoint.id = id;
    }
    endpoint.request = endpoint.request.clone().normalized();
    if endpoint.request.path.trim().is_empty() {
        return Err("request path is required".to_owned());
    }
    if endpoint.name.trim().is_empty() {
        endpoint.name = format!("{} {}", endpoint.request.method, endpoint.request.path);
    }
    Ok(endpoint)
}

fn parse_scenario(body: Value, id_override: Option<String>) -> Result<ApiScenario, String> {
    let mut scenario: ApiScenario =
        serde_json::from_value(body).map_err(|error| format!("invalid scenario: {error}"))?;
    if let Some(id) = id_override {
        scenario.id = id;
    }
    crate::agent::tools::api_workbench_args::validate_scenario(scenario)
}

fn parse_auth(body: &Value, existing: Option<AuthProfile>) -> Result<AuthProfile, String> {
    let name = body
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .or_else(|| existing.as_ref().map(|profile| profile.name.clone()))
        .unwrap_or_else(|| "Local auth".to_owned());
    let kind = body
        .get("kind")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .or_else(|| existing.as_ref().map(|profile| profile.kind.clone()))
        .unwrap_or_else(|| "bearer".to_owned());
    let canonical = match kind.to_ascii_lowercase().as_str() {
        "bearer" => "bearer",
        "basic" => "basic",
        "apikey" | "api_key" => "apiKey",
        "none" => "none",
        other => return Err(format!("unsupported auth kind {other:?}")),
    };
    let header = if body.get("header").is_some() {
        body.get("header")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    } else {
        existing.as_ref().and_then(|profile| profile.header.clone())
    };
    let query_param = if body.get("queryParam").is_some() {
        body.get("queryParam")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    } else {
        existing
            .as_ref()
            .and_then(|profile| profile.query_param.clone())
    };
    let secret = body
        .get("secret")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .filter(|value| !value.is_empty());
    let mut profile = existing.unwrap_or_default();
    profile.name = name;
    profile.kind = canonical.to_owned();
    profile.header = header;
    profile.query_param = query_param;
    if secret.is_some() {
        profile.secret = secret;
    }
    if canonical == "none" {
        profile.secret = None;
    }
    Ok(profile)
}

/// GET /api/scopes/{id}/api/endpoints
pub(crate) async fn api_list_endpoints(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let (store, root) = match workbench_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    match tokio::task::spawn_blocking(move || store.list_api_endpoints(Path::new(&root))).await {
        Ok(Ok(endpoints)) => Json(json!({ "endpoints": endpoints })).into_response(),
        Ok(Err(error)) => internal("could not list endpoints", error),
        Err(error) => internal("endpoint task failed", error),
    }
}

/// POST /api/scopes/{id}/api/endpoints
pub(crate) async fn api_create_endpoint(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<Value>,
) -> Response {
    let (store, root) = match workbench_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let endpoint = match parse_endpoint(body, None) {
        Ok(endpoint) => endpoint,
        Err(message) => return bad_request(message),
    };
    match tokio::task::spawn_blocking(move || store.save_api_endpoint(Path::new(&root), &endpoint))
        .await
    {
        Ok(Ok(saved)) => Json(saved).into_response(),
        Ok(Err(error)) => bad_request(error.to_string()),
        Err(error) => internal("endpoint task failed", error),
    }
}

/// PUT /api/scopes/{id}/api/endpoints/{endpoint_id}
pub(crate) async fn api_update_endpoint(
    State(state): State<Arc<AppState>>,
    AxumPath((id, endpoint_id)): AxumPath<(String, String)>,
    Json(body): Json<Value>,
) -> Response {
    let (store, root) = match workbench_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let endpoint = match parse_endpoint(body, Some(endpoint_id)) {
        Ok(endpoint) => endpoint,
        Err(message) => return bad_request(message),
    };
    match tokio::task::spawn_blocking(move || store.save_api_endpoint(Path::new(&root), &endpoint))
        .await
    {
        Ok(Ok(saved)) => Json(saved).into_response(),
        Ok(Err(error)) => bad_request(error.to_string()),
        Err(error) => internal("endpoint task failed", error),
    }
}

/// DELETE /api/scopes/{id}/api/endpoints/{endpoint_id}
pub(crate) async fn api_delete_endpoint(
    State(state): State<Arc<AppState>>,
    AxumPath((id, endpoint_id)): AxumPath<(String, String)>,
) -> Response {
    let (store, root) = match workbench_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    match tokio::task::spawn_blocking(move || {
        store.delete_api_endpoint(Path::new(&root), &endpoint_id)
    })
    .await
    {
        Ok(Ok(deleted)) => Json(json!({ "ok": true, "deleted": deleted })).into_response(),
        Ok(Err(error)) => bad_request(error.to_string()),
        Err(error) => internal("endpoint task failed", error),
    }
}

/// GET /api/scopes/{id}/api/scenarios
pub(crate) async fn api_list_scenarios(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let (store, root) = match workbench_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    match tokio::task::spawn_blocking(move || store.list_api_scenarios(Path::new(&root))).await {
        Ok(Ok(scenarios)) => Json(json!({ "scenarios": scenarios })).into_response(),
        Ok(Err(error)) => internal("could not list scenarios", error),
        Err(error) => internal("scenario task failed", error),
    }
}

/// POST /api/scopes/{id}/api/scenarios
pub(crate) async fn api_create_scenario(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<Value>,
) -> Response {
    let (store, root) = match workbench_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let scenario = match parse_scenario(body, None) {
        Ok(scenario) => scenario,
        Err(message) => return bad_request(message),
    };
    match tokio::task::spawn_blocking(move || -> Result<ApiScenario, String> {
        let existing = store
            .list_api_scenarios(Path::new(&root))
            .map_err(|error| error.to_string())?;
        if let Some(found) = existing
            .iter()
            .find(|item| item.name.trim().eq_ignore_ascii_case(&scenario.name))
        {
            return Err(format!(
                "scenario name {:?} already exists (id {}); update that scenario by id instead of creating a duplicate",
                scenario.name, found.id
            ));
        }
        store
            .save_api_scenario(Path::new(&root), &scenario)
            .map_err(|error| error.to_string())
    })
    .await
    {
        Ok(Ok(saved)) => Json(saved).into_response(),
        Ok(Err(error)) => bad_request(error),
        Err(error) => internal("scenario task failed", error),
    }
}

/// PUT /api/scopes/{id}/api/scenarios/{scenario_id}
pub(crate) async fn api_update_scenario(
    State(state): State<Arc<AppState>>,
    AxumPath((id, scenario_id)): AxumPath<(String, String)>,
    Json(body): Json<Value>,
) -> Response {
    let (store, root) = match workbench_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let scenario = match parse_scenario(body, Some(scenario_id)) {
        Ok(scenario) => scenario,
        Err(message) => return bad_request(message),
    };
    match tokio::task::spawn_blocking(move || store.save_api_scenario(Path::new(&root), &scenario))
        .await
    {
        Ok(Ok(saved)) => Json(saved).into_response(),
        Ok(Err(error)) => bad_request(error.to_string()),
        Err(error) => internal("scenario task failed", error),
    }
}

/// DELETE /api/scopes/{id}/api/scenarios/{scenario_id}
pub(crate) async fn api_delete_scenario(
    State(state): State<Arc<AppState>>,
    AxumPath((id, scenario_id)): AxumPath<(String, String)>,
) -> Response {
    let (store, root) = match workbench_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    match tokio::task::spawn_blocking(move || {
        store.delete_api_scenario(Path::new(&root), &scenario_id)
    })
    .await
    {
        Ok(Ok(deleted)) => Json(json!({ "ok": true, "deleted": deleted })).into_response(),
        Ok(Err(error)) => bad_request(error.to_string()),
        Err(error) => internal("scenario task failed", error),
    }
}

/// GET /api/scopes/{id}/api/auth
pub(crate) async fn api_list_auth(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let (store, root) = match workbench_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    match tokio::task::spawn_blocking(move || store.list_auth_profiles(Path::new(&root))).await {
        Ok(Ok(profiles)) => {
            let masked: Vec<Value> = profiles.iter().map(AuthProfile::masked).collect();
            Json(json!({ "profiles": masked })).into_response()
        }
        Ok(Err(error)) => internal("could not list auth profiles", error),
        Err(error) => internal("auth task failed", error),
    }
}

/// POST /api/scopes/{id}/api/auth
pub(crate) async fn api_create_auth(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<Value>,
) -> Response {
    let (store, root) = match workbench_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let profile = match parse_auth(&body, None) {
        Ok(profile) => profile,
        Err(message) => return bad_request(message),
    };
    match tokio::task::spawn_blocking(move || store.save_auth_profile(Path::new(&root), &profile))
        .await
    {
        Ok(Ok(saved)) => Json(saved.masked()).into_response(),
        Ok(Err(error)) => bad_request(error.to_string()),
        Err(error) => internal("auth task failed", error),
    }
}

/// PUT /api/scopes/{id}/api/auth/{profile_id}
pub(crate) async fn api_update_auth(
    State(state): State<Arc<AppState>>,
    AxumPath((id, profile_id)): AxumPath<(String, String)>,
    Json(body): Json<Value>,
) -> Response {
    let (store, root) = match workbench_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let existing = {
        let store = Arc::clone(&store);
        let root = root.clone();
        let profile_id = profile_id.clone();
        match tokio::task::spawn_blocking(move || {
            store.get_auth_profile(Path::new(&root), &profile_id)
        })
        .await
        {
            Ok(Ok(existing)) => existing,
            Ok(Err(error)) => return bad_request(error.to_string()),
            Err(error) => return internal("auth task failed", error),
        }
    };
    let mut profile = match parse_auth(&body, existing) {
        Ok(profile) => profile,
        Err(message) => return bad_request(message),
    };
    profile.id = profile_id;
    match tokio::task::spawn_blocking(move || store.save_auth_profile(Path::new(&root), &profile))
        .await
    {
        Ok(Ok(saved)) => Json(saved.masked()).into_response(),
        Ok(Err(error)) => bad_request(error.to_string()),
        Err(error) => internal("auth task failed", error),
    }
}

/// DELETE /api/scopes/{id}/api/auth/{profile_id}
pub(crate) async fn api_delete_auth(
    State(state): State<Arc<AppState>>,
    AxumPath((id, profile_id)): AxumPath<(String, String)>,
) -> Response {
    let (store, root) = match workbench_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    match tokio::task::spawn_blocking(move || {
        store.delete_auth_profile(Path::new(&root), &profile_id)
    })
    .await
    {
        Ok(Ok(deleted)) => Json(json!({ "ok": true, "deleted": deleted })).into_response(),
        Ok(Err(error)) => bad_request(error.to_string()),
        Err(error) => internal("auth task failed", error),
    }
}
