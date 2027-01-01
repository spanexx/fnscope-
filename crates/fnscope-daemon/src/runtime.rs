//! Daemon startup, recovery, discovery publication and graceful shutdown.

use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::Value;

use crate::config::DaemonConfig;
use crate::discovery::{self, DaemonDiscovery};
use crate::lock::DaemonLock;
use crate::supervisor::DaemonSupervisor;
use crate::DAEMON_VERSION;

/// Outcome of starting one daemon runtime.
pub enum DaemonStart {
    /// This process now owns the daemon and its listener.
    Running(DaemonRuntime),
    /// A compatible healthy daemon already serves this store.
    AlreadyRunning(DaemonDiscovery),
}

/// Running daemon owning the workspace server, lock, discovery record and token.
pub struct DaemonRuntime {
    config: DaemonConfig,
    discovery: DaemonDiscovery,
    token: String,
    server: Option<fnscope_server::WorkspaceServer>,
    lock: Option<DaemonLock>,
    supervisor: DaemonSupervisor,
}

impl DaemonRuntime {
    /// Starts the daemon, reuses a compatible existing instance, or fails explicitly.
    pub async fn start(config: DaemonConfig) -> Result<DaemonStart> {
        config.ensure_dirs()?;
        if let Some(existing) = inspect_existing(&config)? {
            return Ok(DaemonStart::AlreadyRunning(existing));
        }
        let lock = match DaemonLock::acquire(&config.lock_path) {
            Ok(lock) => lock,
            Err(error) => {
                // Another daemon may be mid-startup; wait boundedly for its discovery.
                for _ in 0..50 {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    if let Ok(Some(existing)) = inspect_existing(&config) {
                        return Ok(DaemonStart::AlreadyRunning(existing));
                    }
                }
                return Err(error).context("another daemon owns this store");
            }
        };
        config.prepare_log()?;
        let token = discovery::load_or_create_token(&config.token_path)?;
        let store = fnscope_store::Store::open(&config.db_path)
            .with_context(|| format!("opening daemon store {}", config.db_path.display()))?;
        let recovered = store.interrupt_dangling_turns().unwrap_or(0);
        let workspace = fnscope_server::stored_workspace_config(
            &store,
            config.bind,
            fnscope_server::InvokeMode::Simulate,
        )?;
        drop(store);
        let server = fnscope_server::WorkspaceServer::start(workspace)
            .await
            .context("starting the daemon workspace server")?;
        server.set_daemon_token(Some(token.clone()));
        let addr = server.addr();
        let discovery = DaemonDiscovery {
            port: addr.port(),
            pid: std::process::id(),
            version: DAEMON_VERSION.to_owned(),
            started_at: chrono::Utc::now().to_rfc3339(),
            schema: fnscope_store::STORE_SCHEMA_VERSION,
            token_file: config.token_path.clone(),
            db: Some(config.db_path.clone()),
            ui_hash: fnscope_server::ui_build_hash(),
        };
        if let Err(error) = discovery::write_discovery(&config.discovery_path, &discovery) {
            server.shutdown().await;
            return Err(error);
        }
        append_log(
            &config.log_path,
            &format!(
                "daemon started pid={} port={} schema={} recoveredTurns={recovered}",
                discovery.pid, discovery.port, discovery.schema
            ),
        );
        Ok(DaemonStart::Running(Self {
            config,
            discovery,
            token,
            server: Some(server),
            lock: Some(lock),
            supervisor: DaemonSupervisor::new(),
        }))
    }

    /// Runs the daemon in this process until Ctrl+C or SIGTERM.
    pub async fn run_until_signal(config: DaemonConfig) -> Result<()> {
        match Self::start(config).await? {
            DaemonStart::AlreadyRunning(existing) => {
                println!(
                    "fnscope daemon already running on http://127.0.0.1:{} (pid {})",
                    existing.port, existing.pid
                );
                Ok(())
            }
            DaemonStart::Running(runtime) => {
                println!(
                    "fnscope daemon listening on http://127.0.0.1:{}",
                    runtime.discovery.port
                );
                runtime.wait_for_shutdown().await
            }
        }
    }

    /// Discovery record for the live listener.
    pub fn discovery(&self) -> &DaemonDiscovery {
        &self.discovery
    }

    /// Token installed on the server for client authentication.
    pub fn token(&self) -> &str {
        &self.token
    }

    /// Shutdowns boundedly: stop server and sidecars, remove discovery, release lock.
    pub async fn shutdown(mut self) {
        if let Some(server) = self.server.take() {
            server.shutdown().await;
        }
        self.supervisor.shutdown_all();
        if let Ok(Some(current)) = discovery::read_discovery(&self.config.discovery_path) {
            if current.pid == std::process::id() {
                let _ = discovery::remove_discovery(&self.config.discovery_path);
            }
        }
        self.lock.take();
        append_log(
            &self.config.log_path,
            &format!("daemon stopped pid={}", self.discovery.pid),
        );
    }

    /// Waits for an OS shutdown signal, then runs graceful shutdown.
    async fn wait_for_shutdown(self) -> Result<()> {
        #[cfg(unix)]
        {
            let mut terminate =
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            }
        }
        #[cfg(not(unix))]
        {
            let _ = tokio::signal::ctrl_c().await;
        }
        self.shutdown().await;
        Ok(())
    }
}

/// Returns a live compatible daemon, removes a stale record, or rejects incompatible state.
fn inspect_existing(config: &DaemonConfig) -> Result<Option<DaemonDiscovery>> {
    let Some(existing) = discovery::read_discovery(&config.discovery_path)? else {
        return Ok(None);
    };
    let Some(health) = discovery::probe_health(existing.port) else {
        let _ = discovery::remove_discovery(&config.discovery_path);
        return Ok(None);
    };
    let incompatible = existing.version != DAEMON_VERSION
        || health.version != DAEMON_VERSION
        || existing.schema != fnscope_store::STORE_SCHEMA_VERSION
        || health.schema != fnscope_store::STORE_SCHEMA_VERSION
        || health.ui_hash != fnscope_server::ui_build_hash()
        || (health.pid != 0 && health.pid != existing.pid);
    if incompatible {
        anyhow::bail!(
            "an incompatible fnscope daemon (version {}, schema {}, pid {}) is running on port {}; stop it before starting this build",
            existing.version,
            existing.schema,
            existing.pid,
            existing.port
        );
    }
    let token = discovery::read_token(&existing.token_file)
        .with_context(|| format!("reading token for pid {}", existing.pid))?;
    let (status, body) = discovery::request_status(existing.port, &token)?;
    if status != 200 || !daemon_status_matches(&body, existing.pid) {
        anyhow::bail!(
            "the daemon on port {} rejected its token file or reported a different process; stop it before restarting",
            existing.port
        );
    }
    Ok(Some(existing))
}

/// True when an authenticated status reply names the daemon process in discovery.
fn daemon_status_matches(body: &Value, pid: u32) -> bool {
    body.get("daemon").and_then(Value::as_bool) == Some(true)
        && body.get("pid").and_then(Value::as_u64) == Some(u64::from(pid))
}

/// Appends one timestamped line to the daemon log; logging failures are non-fatal.
fn append_log(path: &Path, message: &str) {
    use std::io::Write as _;
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "{} {message}", chrono::Utc::now().to_rfc3339());
    }
}
