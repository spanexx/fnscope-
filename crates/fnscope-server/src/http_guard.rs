use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};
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

/// Rejects foreign `Host`/`Origin` values so a browser cannot be rebound onto this server.
pub(crate) async fn security_guard(
    State(state): State<Arc<AppState>>,
    request: Request,
    next: Next,
) -> Response {
    if let Some(host) = request.headers().get(header::HOST) {
        let host = host.to_str().unwrap_or("");
        if !authority_allowed(host, state.bind) {
            return error_response(
                StatusCode::BAD_REQUEST,
                "host must name the local machine".to_owned(),
            );
        }
    }

    if let Some(origin) = request.headers().get(header::ORIGIN) {
        let origin = origin.to_str().unwrap_or("");
        if !origin_allowed(origin, state.bind) {
            return error_response(
                StatusCode::FORBIDDEN,
                "cross-origin requests are not allowed".to_owned(),
            );
        }
    }

    if let Some(site) = request.headers().get("sec-fetch-site") {
        if site.to_str().unwrap_or("") == "cross-site" {
            return error_response(
                StatusCode::FORBIDDEN,
                "cross-site requests are not allowed".to_owned(),
            );
        }
    }

    let auth = state
        .auth_token
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    let set_cookie = match auth
        .as_deref()
        .map(|token| daemon_auth_decision(token, &request))
    {
        Some(DaemonAuth::Rejected(response)) => return response,
        Some(DaemonAuth::Allowed(cookie)) => cookie,
        None => None,
    };
    let mut response = next.run(request).await;
    if let Some(cookie) = set_cookie {
        if let Ok(value) = header::HeaderValue::from_str(&cookie) {
            response.headers_mut().append(header::SET_COOKIE, value);
        }
    }
    response
}

/// Result of checking a daemon-authenticated request.
#[derive(Debug)]
enum DaemonAuth {
    /// Request may continue; a matching query token also seeds the browser cookie.
    Allowed(Option<String>),
    /// Request is missing or carries the wrong token.
    Rejected(Response),
}

/// Allows static assets and health, but guards every `/api/*` route when a token is active.
fn daemon_auth_decision(expected: &str, request: &Request) -> DaemonAuth {
    let path = request.uri().path();
    let query_token = request.uri().query().and_then(query_token_value);
    let authorized = daemon_token_authorized(expected, request.headers(), query_token);
    let set_cookie = query_token
        .filter(|token| *token == expected)
        .map(daemon_cookie_header);
    if path == "/api/health" || !path.starts_with("/api/") || authorized {
        return DaemonAuth::Allowed(set_cookie);
    }
    DaemonAuth::Rejected(error_response(
        StatusCode::UNAUTHORIZED,
        "daemon authentication required; open the daemon URL with its token or send Authorization: Bearer <token>".to_owned(),
    ))
}

/// True when the request proves the daemon token through a header, cookie or query.
fn daemon_token_authorized(expected: &str, headers: &HeaderMap, query_token: Option<&str>) -> bool {
    if headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .is_some_and(|token| token.trim() == expected)
    {
        return true;
    }
    if headers
        .get("x-fnscope-token")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|token| token.trim() == expected)
    {
        return true;
    }
    query_token == Some(expected) || cookie_token(headers).as_deref() == Some(expected)
}

/// Reads `token` from a query string without decoding hex tokens.
fn query_token_value(query: &str) -> Option<&str> {
    query.split('&').find_map(|pair| {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        (name == "token" && !value.is_empty()).then_some(value)
    })
}

/// Reads the browser bootstrap cookie set by a tokenized root URL.
fn cookie_token(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok())
        .and_then(|cookies| {
            cookies.split(';').find_map(|part| {
                let (name, value) = part.trim().split_once('=')?;
                (name == "fnscope_token" && !value.is_empty()).then(|| value.to_owned())
            })
        })
}

/// Builds the strict same-origin cookie used by the browser and Tauri WebView.
fn daemon_cookie_header(token: &str) -> String {
    format!("fnscope_token={token}; Path=/; HttpOnly; SameSite=Strict")
}

/// Reports whether a `Host`/authority names this machine.
pub(crate) fn authority_allowed(authority: &str, bind: SocketAddr) -> bool {
    let host = authority_host(authority);
    if is_loopback_host(host) {
        return true;
    }
    match host.parse::<IpAddr>() {
        Ok(ip) => bind.ip().is_unspecified() || ip == bind.ip(),
        Err(_) => false,
    }
}

/// Extracts the host part of `host:port` or `[ipv6]:port`.
pub(crate) fn authority_host(authority: &str) -> &str {
    let authority = authority.trim();
    if let Some(rest) = authority.strip_prefix('[') {
        return rest.split(']').next().unwrap_or(authority);
    }
    match authority.rsplit_once(':') {
        Some((host, port))
            if !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            host
        }
        _ => authority,
    }
}

/// Reports whether a host string is a loopback name or address.
pub(crate) fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false)
}

#[cfg(test)]
#[path = "daemon_auth_tests.rs"]
mod daemon_auth_tests;

static DAEMON_STARTED: OnceLock<Instant> = OnceLock::new();

/// Process uptime in milliseconds since the first health or status probe.
pub(crate) fn uptime_ms() -> u64 {
    DAEMON_STARTED
        .get_or_init(Instant::now)
        .elapsed()
        .as_millis()
        .try_into()
        .unwrap_or(u64::MAX)
}

/// Authenticated daemon status table; `security_guard` enforces the token.
pub(crate) fn daemon_status_router() -> Router<Arc<AppState>> {
    Router::new().route("/api/daemon/status", get(daemon_status))
}

/// Reports daemon lifecycle, schema, active turns, watcher claims and engine state.
async fn daemon_status(State(state): State<Arc<AppState>>) -> Json<Value> {
    let mut active_turns = 0usize;
    let mut watcher_claims = 0usize;
    if let Some(store) = state.registry.store() {
        if let Ok(projects) = store.list_projects() {
            for project in projects {
                if let Ok(turns) = store.list_turns(&project.root) {
                    active_turns += turns
                        .iter()
                        .filter(|turn| {
                            matches!(turn.status.as_str(), "queued" | "running" | "waiting")
                        })
                        .count();
                }
            }
        }
        watcher_claims = store.count_active_watcher_claims().unwrap_or(0);
    }
    let opencode = state.opencode.status();
    let auth_required = state
        .auth_token
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .is_some();
    Json(json!({
        "ok": true,
        "daemon": true,
        "pid": std::process::id(),
        "version": env!("CARGO_PKG_VERSION"),
        "schema": fnscope_store::STORE_SCHEMA_VERSION,
        "uptimeMs": uptime_ms(),
        "bind": state.bind.to_string(),
        "authRequired": auth_required,
        "activeTurns": active_turns,
        "watcherClaims": watcher_claims,
        "opencode": {
            "available": opencode.available,
            "runtime": opencode.runtime,
        },
    }))
}

impl crate::WorkspaceServer {
    /// Installs or clears the per-install bearer token before clients are told the port.
    pub fn set_daemon_token(&self, token: Option<String>) {
        *self
            .state
            .auth_token
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = token;
    }
}

/// Reports whether an `Origin` header points back at this local server.
pub(crate) fn origin_allowed(origin: &str, bind: SocketAddr) -> bool {
    let rest = origin
        .trim()
        .strip_prefix("http://")
        .or_else(|| origin.trim().strip_prefix("https://"));
    match rest {
        Some(rest) => {
            let authority = rest.split('/').next().unwrap_or("");
            authority_allowed(authority, bind)
        }
        None => false,
    }
}
