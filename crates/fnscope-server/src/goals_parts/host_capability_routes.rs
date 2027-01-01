//! HTTP routes for Era B host-capability consent policy, per-app allow/deny and audit.

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use fnscope_store::{HostCapabilityPolicy, Store};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

use crate::{error_response, AppState};

use super::core::{bad_request, blocking_error};

/// Router fragment merged into the strategy router.
pub(crate) fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/host/capabilities", get(capability_status))
        .route(
            "/api/host/capabilities/policy",
            get(get_policy).put(put_policy),
        )
        .route("/api/host/capabilities/authorize", post(authorize))
        .route("/api/host/capabilities/audit", get(list_audit))
}

fn global_store(state: &AppState) -> Option<Arc<Store>> {
    state.registry.store()
}

fn string_list(body: &Value, key: &str, fallback: &[String]) -> Result<Vec<String>, String> {
    let Some(value) = body.get(key) else {
        return Ok(fallback.to_vec());
    };
    let Some(items) = value.as_array() else {
        return Err(format!("{key} must be an array of strings"));
    };
    Ok(items
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect())
}

fn bool_field(body: &Value, key: &str, fallback: bool) -> bool {
    body.get(key).and_then(Value::as_bool).unwrap_or(fallback)
}

fn policy_from_body(
    body: &Value,
    existing: Option<&HostCapabilityPolicy>,
) -> Result<HostCapabilityPolicy, String> {
    let base = existing.cloned().unwrap_or_default();
    Ok(HostCapabilityPolicy {
        default_consent: body
            .get("defaultConsent")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or(base.default_consent),
        allow_apps: string_list(body, "allowApps", &base.allow_apps)?,
        deny_apps: string_list(body, "denyApps", &base.deny_apps)?,
        screen_capture: bool_field(body, "screenCapture", base.screen_capture),
        input_injection: bool_field(body, "inputInjection", base.input_injection),
        accessibility: bool_field(body, "accessibility", base.accessibility),
        kill_switch: bool_field(body, "killSwitch", base.kill_switch),
        updated_at: base.updated_at,
    })
}

/// GET /api/host/capabilities — status names the policy seam honestly.
async fn capability_status(State(state): State<Arc<AppState>>) -> Response {
    let Some(store) = global_store(&state) else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    let policy = tokio::task::spawn_blocking(move || store.get_host_capability_policy()).await;
    match policy {
        Ok(Ok(policy)) => Json(json!({
            "era": "B",
            "hostExecution": "not_present",
            "capabilities": {
                "screenCapture": false,
                "inputInjection": false,
                "accessibility": false,
            },
            "policy": policy,
        }))
        .into_response(),
        Ok(Err(error)) => bad_request(format!("could not read host policy: {error}")),
        Err(error) => blocking_error("host policy task failed", error),
    }
}

/// GET /api/host/capabilities/policy
async fn get_policy(State(state): State<Arc<AppState>>) -> Response {
    let Some(store) = global_store(&state) else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    let policy = tokio::task::spawn_blocking(move || store.get_host_capability_policy()).await;
    match policy {
        Ok(Ok(policy)) => Json(policy).into_response(),
        Ok(Err(error)) => bad_request(format!("could not read host policy: {error}")),
        Err(error) => blocking_error("host policy task failed", error),
    }
}

/// PUT /api/host/capabilities/policy — merge/save normalized consent and allow/deny lists.
async fn put_policy(State(state): State<Arc<AppState>>, Json(body): Json<Value>) -> Response {
    let Some(store) = global_store(&state) else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    let existing = match store.get_host_capability_policy() {
        Ok(policy) => policy,
        Err(error) => return bad_request(format!("could not read host policy: {error}")),
    };
    let policy = match policy_from_body(&body, Some(&existing)) {
        Ok(policy) => policy,
        Err(error) => return bad_request(error),
    };
    let saved =
        tokio::task::spawn_blocking(move || store.set_host_capability_policy(&policy)).await;
    match saved {
        Ok(Ok(policy)) => Json(policy).into_response(),
        Ok(Err(error)) => bad_request(format!("could not save host policy: {error}")),
        Err(error) => blocking_error("host policy task failed", error),
    }
}

/// POST /api/host/capabilities/authorize — evaluates, audits, and reports execution unavailable.
async fn authorize(State(state): State<Arc<AppState>>, Json(body): Json<Value>) -> Response {
    let Some(store) = global_store(&state) else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    let app_id = body
        .get("appId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let capability = body
        .get("capability")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let result =
        tokio::task::spawn_blocking(move || store.authorize_host_capability(&app_id, &capability))
            .await;
    match result {
        Ok(Ok(authorization)) => Json(authorization).into_response(),
        Ok(Err(error)) => bad_request(format!("could not authorize host capability: {error}")),
        Err(error) => blocking_error("host capability task failed", error),
    }
}

/// GET /api/host/capabilities/audit?limit=50
async fn list_audit(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let Some(store) = global_store(&state) else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "the system store is unavailable".to_owned(),
        );
    };
    let limit = params
        .get("limit")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(50)
        .clamp(1, 500);
    let listed = tokio::task::spawn_blocking(move || store.list_host_capability_audit(limit)).await;
    match listed {
        Ok(Ok(audit)) => Json(json!({ "audit": audit })).into_response(),
        Ok(Err(error)) => bad_request(format!("could not list host audit: {error}")),
        Err(error) => blocking_error("host audit task failed", error),
    }
}
