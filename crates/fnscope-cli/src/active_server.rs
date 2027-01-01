//! Active-server discovery and forwarding for `fnscope create` and `fnscope mcp`.
//!
//! A running workspace server records itself in `<data dir>/server.json`. The CLI
//! resolves that file first so a create never starts a second listener and the MCP
//! loop can reuse the already-running desktop or CLI server.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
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
/// The record is only trusted after a bounded `GET /api/health` returns the
/// fnscope marker, the same workspace version and the same embedded UI hash.
/// A healthy but older server is not reused: its bundle is exactly what the
/// cache/build-drift guard exists to reject. An omitted `db` falls back to
/// `FNSCOPE_DB`, so a CLI-mode shell session finds the same server as the UI.
pub fn resolve(db: Option<&Path>) -> Option<ActiveServer> {
    let db = db.map(Path::to_path_buf).or_else(crate::env_db);
    let db = db.as_deref();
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
    let Some(health) = probe(server.port) else {
        let _ = fnscope_store::remove_active_server(&path);
        return None;
    };
    let expected_ui = fnscope_server::ui_build_hash();
    if !health_matches(&health, env!("CARGO_PKG_VERSION"), &expected_ui) {
        // Do not stop the process: it may be the desktop app's in-process server.
        // Dropping the record makes every forwarding command start or use a
        // matching server instead of an older bundle.
        let _ = fnscope_store::remove_active_server(&path);
        return None;
    }
    // Never forward a different database's write into the active server's store.
    if let (Some(requested), Some(active_db)) = (db, server.db.as_deref()) {
        if !same_path(requested, active_db) {
            return None;
        }
    }
    remember_daemon_token(server.port, db);
    Some(server)
}

/// Cache of daemon tokens keyed by loopback port for forwarding calls.
fn daemon_tokens() -> &'static Mutex<HashMap<u16, String>> {
    static TOKENS: OnceLock<Mutex<HashMap<u16, String>>> = OnceLock::new();
    TOKENS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Reads and caches the daemon token matching one store/port when present.
fn remember_daemon_token(port: u16, db: Option<&Path>) {
    if let Some(token) = fnscope_daemon::discover_token_for_port(port, db) {
        daemon_tokens()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(port, token);
    }
}

/// Returns the bearer token for a daemon URL when the listener came from discovery.
fn auth_token_for_base(base_url: &str) -> Option<String> {
    let port: u16 = base_url
        .rsplit(':')
        .next()?
        .split('/')
        .next()?
        .parse()
        .ok()?;
    if let Some(token) = daemon_tokens()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(&port)
    {
        return Some(token.clone());
    }
    remember_daemon_token(port, crate::env_db().as_deref());
    daemon_tokens()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(&port)
        .cloned()
}

/// Health fields a reusable server must match, parsed from `/api/health`.
#[derive(Debug, PartialEq, Eq)]
struct Health {
    version: String,
    ui_hash: String,
}

/// True when the live server reports the same version and UI fingerprint.
fn health_matches(health: &Health, version: &str, ui_hash: &str) -> bool {
    health.version == version && health.ui_hash == ui_hash
}

/// Bounded health probe; missing fields mean an older server and a mismatch.
fn probe(port: u16) -> Option<Health> {
    let url = format!("http://127.0.0.1:{port}/api/health");
    let mut response = agent().get(&url).call().ok()?;
    if response.status().as_u16() != 200 {
        return None;
    }
    let body = response.body_mut().read_to_string().ok()?;
    let value: serde_json::Value = serde_json::from_str(&body).ok()?;
    if value.get("ok").and_then(|ok| ok.as_bool()) != Some(true)
        || value.get("tool").and_then(|tool| tool.as_str()) != Some("fnscope")
    {
        return None;
    }
    Some(Health {
        version: value.get("version").and_then(|v| v.as_str())?.to_owned(),
        ui_hash: value.get("ui_hash").and_then(|v| v.as_str())?.to_owned(),
    })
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
    let mut builder = agent().post(&url);
    if let Some(token) = auth_token_for_base(&url) {
        builder = builder.header("authorization", &format!("Bearer {token}"));
    }
    let mut response = builder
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
    let mut builder = agent().post(&url);
    if let Some(token) = auth_token_for_base(&url) {
        builder = builder.header("authorization", &format!("Bearer {token}"));
    }
    let response = builder
        .send_empty()
        .map_err(|error| anyhow::anyhow!("refresh request to {url} failed: {error}"))?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(anyhow::anyhow!("refresh returned HTTP {status}"));
    }
    Ok(())
}

/// Loopback base URL for one workspace server port.
pub fn loopback_url(port: u16) -> String {
    format!("http://127.0.0.1:{port}")
}

/// Sends one request to an active server and returns its status and JSON body.
///
/// A non-JSON error page is wrapped as `{"error": "<text>"}` so callers can surface
/// the server's message instead of a parser failure.
pub fn scoped_request(
    port: u16,
    method: &str,
    path_and_query: &str,
    body: Option<&serde_json::Value>,
) -> Result<(u16, serde_json::Value)> {
    request_json(&loopback_url(port), method, path_and_query, body)
}

/// Sends one JSON request to an explicit base URL (e.g. `FNSCOPE_SERVER_URL`).
///
/// This is the one HTTP shape every forwarding command uses, so `--server`
/// reaches the same routes as the active-server record.
pub fn request_json(
    base_url: &str,
    method: &str,
    path_and_query: &str,
    body: Option<&serde_json::Value>,
) -> Result<(u16, serde_json::Value)> {
    send_json(agent(), base_url, method, path_and_query, body)
}

/// Sends one dispatcher request; tool calls may generate code or scan for minutes.
pub fn dispatch_request(
    base_url: &str,
    method: &str,
    path_and_query: &str,
    body: Option<&serde_json::Value>,
) -> Result<(u16, serde_json::Value)> {
    send_json(dispatch_agent(), base_url, method, path_and_query, body)
}

/// Shared request body: status and parsed JSON, with non-JSON pages wrapped.
fn send_json(
    agent: &ureq::Agent,
    base_url: &str,
    method: &str,
    path_and_query: &str,
    body: Option<&serde_json::Value>,
) -> Result<(u16, serde_json::Value)> {
    let url = format!("{}{path_and_query}", base_url.trim_end_matches('/'));
    let fallback = serde_json::Value::Null;
    let payload = body.unwrap_or(&fallback);
    let auth = auth_token_for_base(base_url).map(|token| format!("Bearer {token}"));
    let mut response = match method {
        "GET" => {
            let mut request = agent.get(&url);
            if let Some(auth) = &auth {
                request = request.header("authorization", auth);
            }
            request.call()
        }
        "POST" => {
            let mut request = agent.post(&url);
            if let Some(auth) = &auth {
                request = request.header("authorization", auth);
            }
            request.send_json(payload)
        }
        "PUT" => {
            let mut request = agent.put(&url);
            if let Some(auth) = &auth {
                request = request.header("authorization", auth);
            }
            request.send_json(payload)
        }
        "DELETE" => {
            let mut request = agent.delete(&url);
            if let Some(auth) = &auth {
                request = request.header("authorization", auth);
            }
            request.call()
        }
        other => anyhow::bail!("unsupported HTTP method {other}"),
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

/// Reads a running server's default scope id from `/api/scopes`.
pub fn default_scope(port: u16) -> Option<String> {
    default_scope_at(&loopback_url(port))
}

/// Same as [`default_scope`] for an explicit base URL.
pub fn default_scope_at(base_url: &str) -> Option<String> {
    let (status, value) = request_json(base_url, "GET", "/api/scopes", None).ok()?;
    if status != 200 {
        return None;
    }
    value
        .get("defaultScope")
        .and_then(|id| id.as_str())
        .map(str::to_owned)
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
    let mut request = agent().get(&url);
    if let Some(token) = auth_token_for_base(&format!("http://127.0.0.1:{port}")) {
        request = request.header("authorization", &format!("Bearer {token}"));
    }
    let mut response = request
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

/// Shared timeout-bounded HTTP client; every call targets a local loopback server.
fn agent() -> &'static ureq::Agent {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT.get_or_init(|| agent_with_timeout(Duration::from_secs(1)))
}

/// Dispatcher client: the same shape with room for a real tool run.
fn dispatch_agent() -> &'static ureq::Agent {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT.get_or_init(|| agent_with_timeout(Duration::from_secs(120)))
}

/// Builds one agent with a global timeout and HTTP statuses kept as values.
fn agent_with_timeout(timeout: Duration) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .build();
    ureq::Agent::new_with_config(config)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reusable_server_must_match_version_and_ui_hash() {
        let health = Health {
            version: "0.18.0".to_owned(),
            ui_hash: "abc123".to_owned(),
        };
        assert!(health_matches(&health, "0.18.0", "abc123"));
        assert!(!health_matches(&health, "0.19.0", "abc123"));
        assert!(!health_matches(&health, "0.18.0", "def456"));
    }
}
