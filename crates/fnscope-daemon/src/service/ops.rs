//! Shared service actions: start, stop, status, logs, doctor and lifecycle glue.

use std::time::Duration;

use anyhow::Result;
use serde_json::json;

use crate::client::DaemonClient;
use crate::config::DaemonConfig;
use crate::discovery;

use super::{platform_installer, ServiceAction, ServiceSpec};

/// Executes one `fnscope service ...` action and prints its result.
pub fn run_service_action(action: ServiceAction, spec: &ServiceSpec) -> Result<()> {
    let client = DaemonClient::new(spec.config.clone());
    match action {
        ServiceAction::Install => {
            let installer = platform_installer(spec);
            installer.install()?;
            println!(
                "installed autostart ({}) at {}",
                installer.label(),
                installer.autostart_path()
            );
            let attached = client.ensure(&spec.program, &spec.command_args())?;
            println!(
                "fnscope daemon running at {} (pid {})",
                attached.base_url(),
                attached.discovery.pid
            );
            Ok(())
        }
        ServiceAction::Uninstall => {
            let installer = platform_installer(spec);
            let was_running = stop_daemon(&spec.config)?;
            installer.uninstall()?;
            println!(
                "removed autostart ({}) {}",
                installer.label(),
                if was_running {
                    "and stopped the daemon"
                } else {
                    "(daemon was not running)"
                }
            );
            Ok(())
        }
        ServiceAction::Start => {
            let attached = client.ensure(&spec.program, &spec.command_args())?;
            println!(
                "fnscope daemon running at {} (pid {})",
                attached.base_url(),
                attached.discovery.pid
            );
            Ok(())
        }
        ServiceAction::Stop => {
            if stop_daemon(&spec.config)? {
                println!("fnscope daemon stopped");
            } else {
                println!("fnscope daemon was not running");
            }
            Ok(())
        }
        ServiceAction::Restart => {
            let _ = stop_daemon(&spec.config)?;
            let attached = client.ensure(&spec.program, &spec.command_args())?;
            println!(
                "fnscope daemon restarted at {} (pid {})",
                attached.base_url(),
                attached.discovery.pid
            );
            Ok(())
        }
        ServiceAction::Status { json: as_json } => print_status(&client, &spec.config, as_json),
        ServiceAction::Logs { lines } => {
            print!("{}", tail_lines(&spec.config.log_path, lines));
            Ok(())
        }
        ServiceAction::Doctor { json: as_json } => doctor(&client, spec, as_json),
    }
}

/// Stops the daemon recorded in discovery with a bounded wait for process exit.
pub fn stop_daemon(config: &DaemonConfig) -> Result<bool> {
    let Some(existing) = discovery::read_discovery(&config.discovery_path)? else {
        return Ok(false);
    };
    let pid = existing.pid;
    if !crate::lock::process_alive(pid) {
        let _ = discovery::remove_discovery(&config.discovery_path);
        let _ = std::fs::remove_file(&config.lock_path);
        return Ok(false);
    }
    #[cfg(unix)]
    unsafe {
        libc::kill(pid as i32, libc::SIGTERM);
    }
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .status();
    }
    for _ in 0..50 {
        if !crate::lock::process_alive(pid) {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    #[cfg(unix)]
    if crate::lock::process_alive(pid) {
        unsafe {
            libc::kill(pid as i32, libc::SIGKILL);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    if crate::lock::process_alive(pid) {
        anyhow::bail!("daemon process {pid} did not stop");
    }
    let _ = discovery::remove_discovery(&config.discovery_path);
    let _ = std::fs::remove_file(&config.lock_path);
    Ok(true)
}

/// Prints `service status` as human-readable lines or one JSON object.
fn print_status(client: &DaemonClient, config: &DaemonConfig, as_json: bool) -> Result<()> {
    match client.attach() {
        Ok(Some(attached)) => {
            let (status, body) = attached.request_json("GET", "/api/daemon/status", None)?;
            if status != 200 {
                anyhow::bail!("daemon status returned HTTP {status}");
            }
            if as_json {
                println!("{}", serde_json::to_string_pretty(&body)?);
            } else {
                println!(
                    "fnscope daemon healthy: http://127.0.0.1:{} pid={} version={} schema={} uptimeMs={}",
                    attached.discovery.port,
                    body.get("pid").and_then(|v| v.as_u64()).unwrap_or(0),
                    body.get("version").and_then(|v| v.as_str()).unwrap_or("?"),
                    body.get("schema").and_then(|v| v.as_i64()).unwrap_or(0),
                    body.get("uptimeMs").and_then(|v| v.as_u64()).unwrap_or(0),
                );
            }
        }
        Ok(None) => {
            if as_json {
                println!("{}", json!({ "running": false, "db": config.db_path }));
            } else {
                println!("fnscope daemon is not running");
            }
        }
        Err(error) => {
            if as_json {
                println!(
                    "{}",
                    json!({ "running": false, "error": error.to_string(), "db": config.db_path })
                );
            } else {
                println!("fnscope daemon is not healthy: {error}");
            }
        }
    }
    Ok(())
}

/// Checks binary, autostart, discovery, health and token; prints a report.
fn doctor(client: &DaemonClient, spec: &ServiceSpec, as_json: bool) -> Result<()> {
    let installer = platform_installer(spec);
    let binary_ok = spec.program.is_file();
    let autostart_ok = installer.is_installed();
    let discovery = discovery::read_discovery(&spec.config.discovery_path);
    let discovery_ok = matches!(&discovery, Ok(Some(_)));
    let health = discovery
        .as_ref()
        .ok()
        .and_then(|value| value.as_ref())
        .and_then(|existing| discovery::probe_health(existing.port));
    let health_ok = health.is_some();
    let attach = client.attach();
    let auth_ok = matches!(&attach, Ok(Some(_)));
    let checks = vec![
        ("binary", binary_ok, spec.program.display().to_string()),
        ("autostart", autostart_ok, installer.autostart_path()),
        (
            "discovery",
            discovery_ok,
            spec.config.discovery_path.display().to_string(),
        ),
        (
            "health",
            health_ok,
            health
                .as_ref()
                .map(|value| format!("{} pid={}", value.version, value.pid))
                .unwrap_or_else(|| "unreachable".to_owned()),
        ),
        (
            "token",
            auth_ok,
            attach
                .as_ref()
                .err()
                .map(|error| error.to_string())
                .unwrap_or_else(|| "authenticated".to_owned()),
        ),
    ];
    if as_json {
        let rows: Vec<_> = checks
            .iter()
            .map(|(name, ok, detail)| json!({ "name": name, "ok": ok, "detail": detail }))
            .collect();
        println!("{}", serde_json::to_string_pretty(&rows)?);
    } else {
        for (name, ok, detail) in &checks {
            println!("[{}] {name}: {detail}", if *ok { "PASS" } else { "FAIL" });
        }
    }
    if checks.iter().any(|(_, ok, _)| !ok) {
        anyhow::bail!("daemon doctor found failed checks");
    }
    Ok(())
}

/// Returns the last `lines` lines of a log file, or a placeholder when absent.
fn tail_lines(path: &std::path::Path, lines: usize) -> String {
    let Ok(text) = std::fs::read_to_string(path) else {
        return format!("no daemon log at {}\n", path.display());
    };
    let all: Vec<&str> = text.lines().collect();
    let start = all.len().saturating_sub(lines.max(1));
    let mut out = all[start..].join("\n");
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tail_lines_returns_at_most_requested_lines() {
        let path =
            std::env::temp_dir().join(format!("fnscope-daemon-log-{}.log", std::process::id()));
        std::fs::write(&path, "one\ntwo\nthree\n").expect("write log");
        assert_eq!(tail_lines(&path, 2), "two\nthree\n");
        let _ = std::fs::remove_file(path);
    }
}
