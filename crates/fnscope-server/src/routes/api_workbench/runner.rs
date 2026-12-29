//! Runner routes: one-off sends, saved scenario execution and virtual-user load tests.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use fnscope_store::ApiRequestSpec;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{error_response, AppState};

use super::engine::send_request;
use super::load::{run_load, LoadRequest};
use super::profile_map;
use super::scenario::run_scenario;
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

/// Body of `POST /api/scopes/{id}/api/send`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ApiSendRequest {
    #[serde(default)]
    pub(crate) endpoint_id: Option<String>,
    #[serde(default)]
    pub(crate) request: Option<ApiRequestSpec>,
    #[serde(default)]
    pub(crate) base_url: String,
    #[serde(default)]
    pub(crate) variables: HashMap<String, String>,
}

/// Body of `POST /api/scopes/{id}/api/scenarios/{scenario_id}/run`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ApiRunScenarioRequest {
    #[serde(default)]
    pub(crate) base_url: String,
    #[serde(default)]
    pub(crate) variables: HashMap<String, String>,
    #[serde(default)]
    pub(crate) stop_on_failure: Option<bool>,
}

/// Sends one request, resolving an optional saved endpoint when no inline spec is given.
pub(crate) async fn api_send(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<ApiSendRequest>,
) -> Response {
    let (store, root) = match workbench_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let profiles = match profile_map(&store, &root) {
        Ok(profiles) => profiles,
        Err(message) => return bad_request(message),
    };
    let spec = match body.request.clone() {
        Some(spec) => spec,
        None => {
            let endpoint_id = body.endpoint_id.clone().unwrap_or_default();
            let store_clone = Arc::clone(&store);
            let root_clone = root.clone();
            let listed = tokio::task::spawn_blocking(move || {
                store_clone.list_api_endpoints(Path::new(&root_clone))
            })
            .await;
            match listed {
                Ok(Ok(endpoints)) => match endpoints
                    .into_iter()
                    .find(|endpoint| endpoint.id == endpoint_id)
                {
                    Some(endpoint) => endpoint.request,
                    None => return bad_request(format!("unknown endpoint {endpoint_id:?}")),
                },
                Ok(Err(error)) => return internal("could not load endpoints", error),
                Err(error) => return internal("endpoint task failed", error),
            }
        }
    };
    let base_url = body.base_url.clone();
    let variables = body.variables.clone();
    let result = tokio::task::spawn_blocking(move || {
        send_request(
            &spec,
            &base_url,
            &variables,
            &profiles,
            Duration::from_secs(15),
        )
    })
    .await;
    match result {
        Ok(Ok(outcome)) => Json(outcome.to_json()).into_response(),
        Ok(Err(message)) => bad_request(message),
        Err(error) => internal("send task failed", error),
    }
}

/// Runs a saved scenario sequentially and returns the full step report.
pub(crate) async fn api_run_scenario(
    State(state): State<Arc<AppState>>,
    AxumPath((id, scenario_id)): AxumPath<(String, String)>,
    Json(body): Json<ApiRunScenarioRequest>,
) -> Response {
    let (store, root) = match workbench_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let profiles = match profile_map(&store, &root) {
        Ok(profiles) => profiles,
        Err(message) => return bad_request(message),
    };
    let store_clone = Arc::clone(&store);
    let root_clone = root.clone();
    let scenario_id_clone = scenario_id.clone();
    let listed =
        tokio::task::spawn_blocking(move || store_clone.list_api_scenarios(Path::new(&root_clone)))
            .await;
    let scenario = match listed {
        Ok(Ok(scenarios)) => match scenarios
            .into_iter()
            .find(|scenario| scenario.id == scenario_id_clone)
        {
            Some(scenario) => scenario,
            None => return bad_request(format!("unknown scenario {scenario_id:?}")),
        },
        Ok(Err(error)) => return internal("could not load scenarios", error),
        Err(error) => return internal("scenario task failed", error),
    };
    let stop_on_failure = body.stop_on_failure.unwrap_or(true);
    let result = tokio::task::spawn_blocking(move || {
        run_scenario(
            &scenario,
            &body.base_url,
            &body.variables,
            &profiles,
            stop_on_failure,
        )
    })
    .await;
    match result {
        Ok(report) => Json(report).into_response(),
        Err(error) => internal("scenario run failed", error),
    }
}

/// Runs the virtual-user load simulation and returns latency/throughput/failure stats.
pub(crate) async fn api_load(
    State(state): State<Arc<AppState>>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<LoadRequest>,
) -> Response {
    let (store, root) = match workbench_scope(&state, &id) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let profiles = match profile_map(&store, &root) {
        Ok(profiles) => profiles,
        Err(message) => return bad_request(message),
    };
    let result = tokio::task::spawn_blocking(move || run_load(body, &profiles)).await;
    match result {
        Ok(Ok(report)) => Json(report).into_response(),
        Ok(Err(message)) => bad_request(message),
        Err(error) => internal("load task failed", error),
    }
}

/// Small health-shaped probe so clients can confirm the workbench routes exist.
pub(crate) async fn api_workbench_capabilities() -> Response {
    Json(json!({
        "ok": true,
        "protocols": ["http"],
        "methods": ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"],
        "authKinds": ["none", "bearer", "basic", "apiKey"],
        "maxVirtualUsers": super::load::MAX_VIRTUAL_USERS,
        "maxConcurrency": super::load::MAX_CONCURRENCY,
    }))
    .into_response()
}

/// Keeps the `Value` import used for future additive fields without warnings.
#[allow(dead_code)]
fn _value_marker(_: Value) {}
