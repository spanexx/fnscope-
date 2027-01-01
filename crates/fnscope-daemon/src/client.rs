//! Shared daemon discovery client and detached process launcher for CLI/desktop.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::Value;

use crate::config::DaemonConfig;
use crate::discovery;
use crate::lock::process_alive;
use crate::DAEMON_VERSION;

/// Client handle for a live, authenticated daemon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachedDaemon {
    /// Validated discovery record.
    pub discovery: discovery::DaemonDiscovery,
    /// Per-install bearer token.
    pub token: String,
}

impl AttachedDaemon {
    /// Loopback base URL without credentials.
    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.discovery.port)
    }

    /// Browser/Tauri URL carrying the bootstrap token query that sets the cookie.
    pub fn browser_url(&self) -> String {
        format!("{}?token={}", self.base_url(), self.token)
    }

    /// Authorization header value for CLI requests.
    pub fn bearer_header(&self) -> String {
        format!("Bearer {}", self.token)
    }

    /// Sends one authenticated JSON request to the daemon.
    pub fn request_json(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<(u16, Value)> {
        let url = format!("{}{}", self.base_url(), path);
        let auth = self.bearer_header();
        let agent = ureq_agent();
        let mut response = match method {
            "GET" => agent.get(&url).header("authorization", &auth).call(),
            "DELETE" => agent.delete(&url).header("authorization", &auth).call(),
            "POST" => {
                let request = agent.post(&url).header("authorization", &auth);
                match body {
                    Some(payload) => request.send_json(payload),
                    None => request.send_empty(),
                }
            }
            "PUT" => {
                let request = agent.put(&url).header("authorization", &auth);
                match body {
                    Some(payload) => request.send_json(payload),
                    None => request.send_empty(),
                }
            }
            other => anyhow::bail!("unsupported HTTP method {other}"),
        }
        .map_err(|error| anyhow::anyhow!("{method} {url} failed: {error}"))?;
        let status = response.status().as_u16();
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(|error| anyhow::anyhow!("reading reply from {url} failed: {error}"))?;
        let value = serde_json::from_str(&text)
            .unwrap_or_else(|_| serde_json::json!({ "error": text.trim() }));
        Ok((status, value))
    }

    /// Tells a running daemon to refresh its scope registry after an out-of-process write.
    pub fn refresh_workspace(&self) -> Result<()> {
        let (status, value) = self.request_json("POST", "/api/workspace/refresh", None)?;
        if status != 200 {
            anyhow::bail!(
                "daemon workspace refresh returned HTTP {status}: {}",
                value
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown error")
            );
        }
        Ok(())
    }
}

/// Returns the stored bearer token when a daemon discovery names this loopback port.
pub fn discover_token_for_port(port: u16, db: Option<&Path>) -> Option<String> {
    let config = DaemonConfig::for_db(db, std::net::SocketAddr::from(([127, 0, 0, 1], port)));
    let record = discovery::read_discovery(&config.discovery_path).ok()??;
    if record.port != port {
        return None;
    }
    discovery::read_token(&record.token_file).ok()
}

/// Discovers, validates, and if needed launches the per-user daemon.
pub struct DaemonClient {
    config: DaemonConfig,
}

impl DaemonClient {
    /// Binds the client to one store's daemon paths.
    pub fn new(config: DaemonConfig) -> Self {
        Self { config }
    }

    /// Returns the healthy authenticated daemon, removing stale discovery records.
    pub fn attach(&self) -> Result<Option<AttachedDaemon>> {
        let Some(existing) = discovery::read_discovery(&self.config.discovery_path)? else {
            return Ok(None);
        };
        let Some(health) = discovery::probe_health(existing.port) else {
            let _ = discovery::remove_discovery(&self.config.discovery_path);
            return Ok(None);
        };
        if health.version != DAEMON_VERSION
            || existing.version != DAEMON_VERSION
            || health.schema != fnscope_store::STORE_SCHEMA_VERSION
            || existing.schema != fnscope_store::STORE_SCHEMA_VERSION
            || health.ui_hash != fnscope_server::ui_build_hash()
            || (health.pid != 0 && health.pid != existing.pid)
        {
            anyhow::bail!(
                "an incompatible fnscope daemon (version {}, schema {}, pid {}) is running on port {}; stop it before using this build",
                existing.version,
                existing.schema,
                existing.pid,
                existing.port
            );
        }
        let token = discovery::read_token(&existing.token_file)
            .with_context(|| format!("reading daemon token {}", existing.token_file.display()))?;
        let (status, body) = discovery::request_status(existing.port, &token)?;
        if status != 200
            || body.get("daemon").and_then(Value::as_bool) != Some(true)
            || body.get("pid").and_then(Value::as_u64) != Some(u64::from(existing.pid))
        {
            anyhow::bail!(
                "the daemon on port {} rejected its token file {}; restart the daemon to refresh credentials",
                existing.port,
                existing.token_file.display()
            );
        }
        Ok(Some(AttachedDaemon {
            discovery: existing,
            token,
        }))
    }

    /// Attaches to a live daemon or starts one detached and waits boundedly for health.
    pub fn ensure(&self, program: &Path, args: &[String]) -> Result<AttachedDaemon> {
        if let Some(attached) = self.attach()? {
            return Ok(attached);
        }
        self.config.ensure_dirs()?;
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.config.log_path)
            .with_context(|| format!("opening daemon log {}", self.config.log_path.display()))?;
        let mut command = Command::new(program);
        command.args(args);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::from(log.try_clone()?))
            .stderr(Stdio::from(log));
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let mut child = command
            .spawn()
            .with_context(|| format!("starting daemon {}", program.display()))?;
        let mut last_error = None;
        for _ in 0..150 {
            match self.attach() {
                Ok(Some(attached)) => return Ok(attached),
                Ok(None) => {}
                Err(error) => last_error = Some(error),
            }
            if let Ok(Some(status)) = child.try_wait() {
                if let Some(error) = last_error {
                    return Err(error);
                }
                anyhow::bail!(
                    "daemon exited with {status} before becoming healthy: {}",
                    tail_file(&self.config.log_path, 1200)
                );
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = kill_child_tree(&mut child);
        if let Some(error) = last_error {
            return Err(error).context("daemon did not become healthy in time");
        }
        anyhow::bail!(
            "daemon did not become healthy within 15s: {}",
            tail_file(&self.config.log_path, 1200)
        );
    }

    /// Reports whether a live process currently owns the daemon lock.
    pub fn owner_alive(&self) -> bool {
        std::fs::read_to_string(&self.config.lock_path)
            .ok()
            .and_then(|text| text.trim().parse::<u32>().ok())
            .is_some_and(process_alive)
    }
}

/// Long-timeout HTTP client for workspace refresh and discovery requests.
fn ureq_agent() -> &'static ureq::Agent {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT.get_or_init(|| {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .http_status_as_error(false)
            .build();
        ureq::Agent::new_with_config(config)
    })
}

/// Kills a child and its process tree on timeout.
fn kill_child_tree(child: &mut std::process::Child) -> std::io::Result<()> {
    if matches!(child.try_wait(), Ok(Some(_))) {
        return Ok(());
    }
    if cfg!(windows) {
        let pid = child.id().to_string();
        let _ = Command::new("taskkill")
            .args(["/PID", &pid, "/T", "/F"])
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
    Ok(())
}

/// Returns the tail of a log file so startup failures name a real cause.
fn tail_file(path: &Path, max_chars: usize) -> String {
    let Ok(text) = std::fs::read_to_string(path) else {
        return "no daemon log output".to_owned();
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return "no daemon log output".to_owned();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= max_chars {
        trimmed.to_owned()
    } else {
        chars[chars.len() - max_chars..].iter().collect()
    }
}
