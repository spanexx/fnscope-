//! Atomic discovery records, token files and bounded daemon health probes.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Discovery record written by a running daemon and read by CLI/desktop clients.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaemonDiscovery {
    /// Loopback port the HTTP server actually bound.
    pub port: u16,
    /// Process id owning the listener.
    pub pid: u32,
    /// fnscope version that started the daemon.
    pub version: String,
    /// RFC3339 start instant.
    pub started_at: String,
    /// SQLite schema version the daemon opened.
    pub schema: i64,
    /// Per-install token file path.
    pub token_file: PathBuf,
    /// Store path owned by the daemon.
    pub db: Option<PathBuf>,
    /// Embedded UI hash, used to reject stale builds.
    pub ui_hash: String,
}

/// Parsed `/api/health` response fields needed to trust a daemon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DaemonHealth {
    /// fnscope version reported by health.
    pub version: String,
    /// Embedded UI build stamp.
    pub ui_hash: String,
    /// Process id reported by health.
    pub pid: u32,
    /// SQLite schema version reported by health.
    pub schema: i64,
}

/// Bounded health probe against one loopback port; `None` when unreachable or invalid.
pub fn probe_health(port: u16) -> Option<DaemonHealth> {
    let url = format!("http://127.0.0.1:{port}/api/health");
    let mut response = probe_agent().get(&url).call().ok()?;
    if response.status().as_u16() != 200 {
        return None;
    }
    let body = response.body_mut().read_to_string().ok()?;
    let value: Value = serde_json::from_str(&body).ok()?;
    if value.get("ok").and_then(Value::as_bool) != Some(true)
        || value.get("tool").and_then(Value::as_str) != Some("fnscope")
    {
        return None;
    }
    Some(DaemonHealth {
        version: value.get("version")?.as_str()?.to_owned(),
        ui_hash: value.get("ui_hash")?.as_str()?.to_owned(),
        pid: value.get("pid").and_then(Value::as_u64).unwrap_or(0) as u32,
        schema: value.get("schema").and_then(Value::as_i64).unwrap_or(0),
    })
}

/// Reads a discovery record, returning `Ok(None)` when the file is absent.
pub fn read_discovery(path: &Path) -> Result<Option<DaemonDiscovery>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(error)
                .with_context(|| format!("reading daemon discovery {}", path.display()));
        }
    };
    let discovery = serde_json::from_str(&text)
        .with_context(|| format!("parsing daemon discovery {}", path.display()))?;
    Ok(Some(discovery))
}

/// Writes the discovery record atomically with a temp file and rename.
pub fn write_discovery(path: &Path, discovery: &DaemonDiscovery) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let temp = path.with_file_name(format!(
        ".{}.tmp",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("daemon.json")
    ));
    std::fs::write(&temp, serde_json::to_vec_pretty(discovery)?)
        .with_context(|| format!("writing daemon discovery {}", temp.display()))?;
    let _ = std::fs::remove_file(path);
    std::fs::rename(&temp, path)
        .with_context(|| format!("installing daemon discovery {}", path.display()))
}

/// Removes a discovery record, ignoring a missing file.
pub fn remove_discovery(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => {
            Err(error).with_context(|| format!("removing daemon discovery {}", path.display()))
        }
    }
}

/// Reads the per-install bearer token from disk.
pub fn read_token(path: &Path) -> Result<String> {
    let token = std::fs::read_to_string(path)
        .with_context(|| format!("reading daemon token {}", path.display()))?;
    let token = token.trim().to_owned();
    if token.is_empty() {
        anyhow::bail!("daemon token {} is empty", path.display());
    }
    Ok(token)
}

/// Loads the existing token or generates and stores a new 256-bit token.
pub fn load_or_create_token(path: &Path) -> Result<String> {
    match read_token(path) {
        Ok(token) if token.len() >= 32 => Ok(token),
        _ => {
            let token = generate_token()?;
            write_token(path, &token)?;
            Ok(token)
        }
    }
}

/// Writes a token file readable only by the current user on Unix platforms.
pub fn write_token(path: &Path, token: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    use std::io::Write as _;
    let mut file = options
        .open(path)
        .with_context(|| format!("opening daemon token {}", path.display()))?;
    file.write_all(token.as_bytes())?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// Generates 32 random bytes as lowercase hex using the OS random source.
fn generate_token() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes)
        .map_err(|error| anyhow::anyhow!("token RNG failed: {error}"))?;
    let mut token = String::with_capacity(64);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut token, "{byte:02x}");
    }
    Ok(token)
}

/// Sends an authenticated `GET /api/daemon/status` and returns its status and JSON body.
pub(crate) fn request_status(port: u16, token: &str) -> Result<(u16, Value)> {
    let url = format!("http://127.0.0.1:{port}/api/daemon/status");
    let mut response = probe_agent()
        .get(&url)
        .header("authorization", &format!("Bearer {token}"))
        .call()
        .with_context(|| format!("probing daemon status at {url}"))?;
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string()?;
    let value = serde_json::from_str(&text).unwrap_or(Value::Null);
    Ok((status, value))
}

/// Shared bounded HTTP client for daemon probes.
pub(crate) fn probe_agent() -> &'static ureq::Agent {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT.get_or_init(|| {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(1)))
            .http_status_as_error(false)
            .build();
        ureq::Agent::new_with_config(config)
    })
}
