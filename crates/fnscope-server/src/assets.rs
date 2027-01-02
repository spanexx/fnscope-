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

/// Serves the single-page application shell with a strict, local-only policy.
pub(crate) async fn index() -> Response {
    asset(INDEX_HTML, "text/html")
}

/// Serves the embedded JavaScript bundle as JavaScript.
pub(crate) async fn app_js() -> Response {
    asset(APP_JS, "text/javascript")
}

/// Serves the pre-paint palette bootstrap as JavaScript.
pub(crate) async fn theme_js() -> Response {
    asset(THEME_JS, "text/javascript")
}

/// Serves the embedded stylesheet as CSS.
pub(crate) async fn app_css() -> Response {
    asset(APP_CSS, "text/css")
}

/// Wraps a static asset with its narrow content type and the embedded-asset CSP.
///
/// Browsers and WebView2 can keep an old bundle for a long-lived tab, so every
/// embedded asset is explicitly uncacheable instead of relying on heuristics.
pub(crate) fn asset(body: &'static str, content_type: &'static str) -> Response {
    (
        StatusCode::OK,
        [
            ("content-type", content_type),
            ("content-security-policy", CONTENT_SECURITY_POLICY),
            ("cache-control", "no-store, no-cache, must-revalidate"),
            ("pragma", "no-cache"),
        ],
        body,
    )
        .into_response()
}

/// Fingerprint of the embedded UI build, read from the served index.html.
///
/// `ui/build.sh` stamps the copy with the same hash `scripts/check-surfaces.sh`
/// compares, so `/api/health` can prove which UI a server is carrying.
pub fn ui_build_hash() -> String {
    const MARKER: &str = "name=\"fnscope-build\" content=\"";
    let Some(start) = INDEX_HTML.find(MARKER) else {
        return "unknown".to_owned();
    };
    let rest = &INDEX_HTML[start + MARKER.len()..];
    let Some(end) = rest.find('"') else {
        return "unknown".to_owned();
    };
    rest[..end].to_owned()
}

/// One server-driven tool manifest for the frontend chip validator.
///
/// It is built from the same catalog the agent advertises, so argument names and
/// enum values cannot drift between the model and the UI.
pub(crate) async fn tool_manifest() -> Json<Value> {
    let policy = fnscope_agent::Policy::build();
    let tools: Vec<Value> = crate::agent::catalog::tools_for_mode("build")
        .into_iter()
        .map(|spec| {
            let frontend = crate::agent::tools::app::FRONTEND_TOOLS.contains(&spec.name.as_str())
                || spec.name.starts_with("app.")
                || spec.name.starts_with("ui.");
            let permission = match policy.evaluate(&spec.name, "*") {
                fnscope_agent::Effect::Allow => "allow",
                fnscope_agent::Effect::Ask => "ask",
                fnscope_agent::Effect::Deny => "deny",
            };
            json!({
                "name": spec.name,
                "description": spec.description,
                "schema": &spec.parameters,
                "parameters": &spec.parameters,
                "origin": if frontend { "frontend" } else { "backend" },
                "permission": permission,
            })
        })
        .collect();
    Json(json!({ "tools": tools }))
}

/// Reports liveness plus whether an assistant runtime can answer a turn.
pub(crate) async fn health(State(state): State<Arc<AppState>>) -> Json<Value> {
    let backend_configured = state
        .ai
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .backend
        .is_some();
    let opencode = state.opencode.status();
    let engines = state.engines.list();
    let configured = backend_configured || engines.active != "builtin";
    Json(json!({
        "ok": true,
        "tool": "fnscope",
        "version": env!("CARGO_PKG_VERSION"),
        "ui_hash": ui_build_hash(),
        "pid": std::process::id(),
        "schema": fnscope_store::STORE_SCHEMA_VERSION,
        "uptimeMs": uptime_ms(),
        "assistant": {
            "configured": configured,
            "agentRuntime": engines.active,
            "opencodeAvailable": opencode.available,
            "opencodeVersion": opencode.version,
        },
    }))
}
