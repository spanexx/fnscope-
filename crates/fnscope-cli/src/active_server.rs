//! Active-server discovery and forwarding for `fnscope create` and `fnscope mcp`.
//!
//! A running workspace server records itself in `<data dir>/server.json`. The CLI
//! resolves that file first so a create never starts a second listener and the MCP
//! loop can reuse the already-running desktop or CLI server.

use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};

/// The active server record, reused from the store crate's shared definition.
pub use fnscope_store::ActiveServer;

/// Marks an active server whose `/api/workspace/create` route is absent (an older build).
#[derive(Debug)]
pub(crate) struct RouteUnavailable(pub(crate) u16);

impl std::fmt::Display for RouteUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the active server does not expose the route (HTTP {})",
            self.0
        )
    }
}

impl std::error::Error for RouteUnavailable {}

/// Resolves a healthy active server, removing a stale or incompatible record.
///
/// The record is only trusted after a bounded `GET /api/health` returns the fnscope
/// marker, so a crashed server's leftover file is dropped rather than obeyed.
pub fn resolve(db: Option<&Path>) -> Option<ActiveServer> {
    let path = fnscope_store::active_server_path(db);
    let server = match fnscope_store::read_active_server(&path) {
        Ok(Some(server)) => server,
        Ok(None) => return None,
        Err(_) => {
            // A malformed record is stale, not authoritative.
            let _ = fnscope_store::remove_active_server(&path);
            return None;
        }
    };
    if !healthy(server.port) {
        let _ = fnscope_store::remove_active_server(&path);
        return None;
    }
    // Never forward a different database's write into the active server's store.
    if let (Some(requested), Some(active_db)) = (db, server.db.as_deref()) {
        if !same_path(requested, active_db) {
            return None;
        }
    }
    Some(server)
}

/// Compares two database paths without requiring either file to exist yet.
fn same_path(left: &Path, right: &Path) -> bool {
    fn absolute(path: &Path) -> std::path::PathBuf {
        std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
    }
    absolute(left) == absolute(right)
}

/// Posts a create request to an active server, returning its scope id and response body.
pub fn create_remote(
    port: u16,
    payload: &serde_json::Value,
) -> Result<(String, serde_json::Value)> {
    let url = format!("http://127.0.0.1:{port}/api/workspace/create");
    let mut response = agent()
        .post(&url)
        .send_json(payload)
        .map_err(|error| anyhow::anyhow!("create request to {url} failed: {error}"))?;
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|error| anyhow::anyhow!("reading create response failed: {error}"))?;
    if status == 404 || status == 405 {
        return Err(RouteUnavailable(status).into());
    }
    if status != 200 {
        return Err(anyhow::anyhow!(
            "create returned HTTP {status}: {}",
            detail(&body)
        ));
    }
    let value: serde_json::Value = serde_json::from_str(&body)
        .with_context(|| format!("create reply was not JSON: {:.200}", body.trim()))?;
    let scope_id = value
        .get("scopeId")
        .and_then(|id| id.as_str())
        .unwrap_or("")
        .to_owned();
    Ok((scope_id, value))
}

/// Asks an active server to refresh its scope registry after an out-of-process write.
pub fn refresh_remote(port: u16) -> Result<()> {
    let url = format!("http://127.0.0.1:{port}/api/workspace/refresh");
    let response = agent()
        .post(&url)
        .send_empty()
        .map_err(|error| anyhow::anyhow!("refresh request to {url} failed: {error}"))?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(anyhow::anyhow!("refresh returned HTTP {status}"));
    }
    Ok(())
}

/// Sends one schema request to an active server and returns its status and JSON body.
///
/// A non-JSON error page is wrapped as `{"error": "<text>"}` so callers can surface
/// the server's message instead of a parser failure.
pub fn scoped_request(
    port: u16,
    method: &str,
    path_and_query: &str,
    body: Option<&serde_json::Value>,
) -> Result<(u16, serde_json::Value)> {
    let url = format!("http://127.0.0.1:{port}{path_and_query}");
    let fallback = serde_json::Value::Null;
    let payload = body.unwrap_or(&fallback);
    let mut response = match method {
        "GET" => agent().get(&url).call(),
        "POST" => agent().post(&url).send_json(payload),
        "PUT" => agent().put(&url).send_json(payload),
        "DELETE" => agent().delete(&url).call(),
        other => anyhow::bail!("unsupported schema method {other}"),
    }
    .map_err(|error| anyhow::anyhow!("{method} {url} failed: {error}"))?;
    let status = response.status().as_u16();
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|error| anyhow::anyhow!("reading response from {url} failed: {error}"))?;
    let value =
        serde_json::from_str(&text).unwrap_or_else(|_| serde_json::json!({ "error": text.trim() }));
    Ok((status, value))
}

/// Reports whether the live server lists a scope id; `None` when the probe fails.
///
/// A 404 on a listed scope means the route is absent (an older server); a 404 on an
/// unlisted scope is a real answer and must not be retried against the local store.
pub fn scope_exists(port: u16, scope_id: &str) -> Option<bool> {
    let value = get_json(port, "/api/scopes").ok()?;
    Some(
        value
            .get("scopes")
            .and_then(|scopes| scopes.as_array())
            .map(|scopes| {
                scopes
                    .iter()
                    .any(|scope| scope.get("id").and_then(|id| id.as_str()) == Some(scope_id))
            })
            .unwrap_or(false),
    )
}

/// Performs a bounded GET and returns the parsed JSON body for a 200 response.
pub(crate) fn get_json(port: u16, path_and_query: &str) -> Result<serde_json::Value> {
    let url = format!("http://127.0.0.1:{port}{path_and_query}");
    let mut response = agent()
        .get(&url)
        .call()
        .map_err(|error| anyhow::anyhow!("request to {url} failed: {error}"))?;
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|error| anyhow::anyhow!("reading response from {url} failed: {error}"))?;
    if status != 200 {
        return Err(anyhow::anyhow!(
            "{url} returned HTTP {status}: {}",
            detail(&body)
        ));
    }
    serde_json::from_str(&body)
        .with_context(|| format!("reply from {url} was not JSON: {:.200}", body.trim()))
}

/// Confirms a port serves the fnscope health marker within the agent's timeout.
fn healthy(port: u16) -> bool {
    let url = format!("http://127.0.0.1:{port}/api/health");
    let Ok(mut response) = agent().get(&url).call() else {
        return false;
    };
    if response.status().as_u16() != 200 {
        return false;
    }
    let Ok(body) = response.body_mut().read_to_string() else {
        return false;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&body) else {
        return false;
    };
    value.get("ok").and_then(|ok| ok.as_bool()) == Some(true)
        && value.get("tool").and_then(|tool| tool.as_str()) == Some("fnscope")
}

/// Shared timeout-bounded HTTP client; every call targets a local loopback server.
fn agent() -> &'static ureq::Agent {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT.get_or_init(|| {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(1)))
            .http_status_as_error(false)
            .build();
        ureq::Agent::new_with_config(config)
    })
}

/// Pulls a readable `error` field from a JSON body, else a trimmed slice.
fn detail(body: &str) -> String {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|value| {
            value
                .get("error")
                .and_then(|error| error.as_str())
                .map(str::to_owned)
        })
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| body.trim().chars().take(400).collect())
}
