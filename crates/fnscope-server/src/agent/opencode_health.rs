//! OpenCode sidecar command construction, API detection and version probing.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::opencode_v2::normalize_version;
use super::{clip_text, OPENCODE_BIN_ENV};
use crate::agent::process::hide_console;

/// Builds the command line for one embedded OpenCode sidecar (`serve --stdio`).
pub(super) fn sidecar_command(bin: &Path) -> Command {
    let mut command = if cfg!(windows)
        && bin
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("cmd"))
    {
        let mut command = Command::new("cmd");
        command.arg("/C").arg(bin);
        command
    } else {
        Command::new(bin)
    };
    command.args(["serve", "--stdio"]);
    hide_console(&mut command);
    command
}

/// Outcome of one legacy `GET /global/health` probe against a starting sidecar.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum SidecarHealthProbe {
    /// A supported v1 sidecar answered 200 with `{"healthy":true}`.
    Healthy,
    /// The endpoint answered like a different server; waiting cannot fix this.
    Incompatible(String),
    /// Not ready yet; keep polling until the startup deadline.
    Pending(String),
}

/// Classifies one legacy health probe so an incompatible binary fails fast.
pub(super) fn classify_sidecar_health(
    status: u16,
    content_type: &str,
    body: &str,
) -> SidecarHealthProbe {
    if status == 200 {
        if serde_json::from_str::<Value>(body)
            .ok()
            .and_then(|value| value.get("healthy").and_then(Value::as_bool))
            == Some(true)
        {
            return SidecarHealthProbe::Healthy;
        }
        let trimmed = body.trim_start();
        let content_type = content_type.to_ascii_lowercase();
        if content_type.contains("text/html")
            || trimmed.starts_with("<!doctype html")
            || trimmed.starts_with("<html")
        {
            return SidecarHealthProbe::Incompatible(format!(
                "GET /global/health returned the OpenCode web UI HTML instead of health JSON and GET /api/info did not return v2 server info; update OpenCode or point {OPENCODE_BIN_ENV} at a compatible binary"
            ));
        }
    }
    if status == 401 && body.contains("UnauthorizedError") {
        return SidecarHealthProbe::Incompatible(format!(
            "OpenCode rejected the sidecar credentials (HTTP 401 at /global/health or /api/info); update OpenCode or point {OPENCODE_BIN_ENV} at a compatible binary"
        ));
    }
    SidecarHealthProbe::Pending(format!("HTTP {status}: {}", clip_text(body, 200)))
}

/// Outcome of one `GET /api/info` probe against a starting sidecar.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum ApiInfoProbe {
    /// OpenCode v2 answered with its server identity/version.
    V2 { version: String },
    /// This endpoint is not the v2 API (legacy v1 fallback is allowed).
    NotV2,
    /// The v2 endpoint rejected the per-sidecar Basic auth password.
    AuthFailed(String),
    /// Not ready yet; keep polling until the startup deadline.
    Pending(String),
}

/// Classifies one `/api/info` probe without any I/O.
pub(super) fn classify_api_info(status: u16, content_type: &str, body: &str) -> ApiInfoProbe {
    if status == 200 {
        let trimmed = body.trim_start();
        let content_type = content_type.to_ascii_lowercase();
        if content_type.contains("text/html")
            || trimmed.starts_with("<!doctype html")
            || trimmed.starts_with("<html")
        {
            return ApiInfoProbe::NotV2;
        }
        if let Ok(value) = serde_json::from_str::<Value>(body) {
            if let Some(version) = value.get("version").and_then(Value::as_str) {
                let normalized = normalize_version(version);
                if !normalized.is_empty() {
                    return ApiInfoProbe::V2 {
                        version: normalized,
                    };
                }
            }
            return ApiInfoProbe::Pending(
                "GET /api/info returned JSON without a server version".to_owned(),
            );
        }
        return ApiInfoProbe::Pending(format!("HTTP 200: {}", clip_text(body, 160)));
    }
    if status == 401 {
        return ApiInfoProbe::AuthFailed(format!(
            "GET /api/info rejected the sidecar password (HTTP 401); update OpenCode or point {OPENCODE_BIN_ENV} at a compatible binary"
        ));
    }
    if matches!(status, 404 | 405) {
        return ApiInfoProbe::NotV2;
    }
    ApiInfoProbe::Pending(format!("HTTP {status}: {}", clip_text(body, 200)))
}

/// Combined startup probe result for v2 `/api/info` with legacy v1 fallback.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum SidecarStartupProbe {
    /// Current v2 API detected, with the server-reported version.
    V2 { version: String },
    /// Legacy v1 API detected through `/global/health`.
    V1,
    /// Unsupported or misconfigured API; waiting cannot fix this.
    Incompatible(String),
    /// Not ready yet; keep polling.
    Pending(String),
}

/// Probes `/api/info` with Basic auth, falling back to legacy `/global/health`.
pub(super) fn probe_sidecar_api(
    agent: &ureq::Agent,
    base_url: &str,
    auth_header: &str,
) -> SidecarStartupProbe {
    let info_url = format!("{base_url}/api/info");
    let mut request = agent.get(&info_url);
    if !auth_header.trim().is_empty() {
        request = request.header("Authorization", auth_header);
    }
    match request.call() {
        Ok(mut response) => {
            let status = response.status().as_u16();
            let content_type = response
                .headers()
                .get("content-type")
                .and_then(|value| value.to_str().ok())
                .unwrap_or("")
                .to_owned();
            let body = response.body_mut().read_to_string().unwrap_or_default();
            match classify_api_info(status, &content_type, &body) {
                ApiInfoProbe::V2 { version } => return SidecarStartupProbe::V2 { version },
                ApiInfoProbe::AuthFailed(detail) => {
                    return SidecarStartupProbe::Incompatible(detail)
                }
                ApiInfoProbe::Pending(detail) => return SidecarStartupProbe::Pending(detail),
                ApiInfoProbe::NotV2 => {}
            }
        }
        Err(error) => return SidecarStartupProbe::Pending(error.to_string()),
    }
    let health_url = format!("{base_url}/global/health");
    match agent.get(&health_url).call() {
        Ok(mut response) => {
            let status = response.status().as_u16();
            let content_type = response
                .headers()
                .get("content-type")
                .and_then(|value| value.to_str().ok())
                .unwrap_or("")
                .to_owned();
            let body = response.body_mut().read_to_string().unwrap_or_default();
            match classify_sidecar_health(status, &content_type, &body) {
                SidecarHealthProbe::Healthy => SidecarStartupProbe::V1,
                SidecarHealthProbe::Incompatible(detail) => {
                    SidecarStartupProbe::Incompatible(detail)
                }
                SidecarHealthProbe::Pending(detail) => SidecarStartupProbe::Pending(detail),
            }
        }
        Err(error) => SidecarStartupProbe::Pending(error.to_string()),
    }
}

/// Picks the most useful detail for the user-facing startup failure message.
pub(super) fn sidecar_health_failure_detail(log_tail: &str, last_probe: &str) -> String {
    let tail = log_tail.trim();
    if !tail.is_empty() {
        return tail.to_owned();
    }
    let probe = last_probe.trim();
    if !probe.is_empty() {
        return probe.to_owned();
    }
    "no diagnostic output from the sidecar".to_owned()
}

/// Runs `<opencode> --version` with a bounded wait and returns the version token.
pub(super) fn binary_version(binary: &Path) -> Option<String> {
    let mut command = if cfg!(windows)
        && binary
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("cmd"))
    {
        let mut command = Command::new("cmd");
        command.arg("/C").arg(binary);
        command
    } else {
        Command::new(binary)
    };
    command
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    hide_console(&mut command);
    let Ok(mut child) = command.spawn() else {
        return None;
    };
    let stdout = child.stdout.take();
    let reader = thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut pipe) = stdout {
            let _ = pipe.read_to_string(&mut text);
        }
        text
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
        }
    }
    let text = reader.join().unwrap_or_default();
    let version = normalize_version(&text);
    (!version.is_empty()).then_some(version)
}

#[cfg(test)]
mod tests {
    use super::super::OPENCODE_BIN_ENV;
    use super::*;

    #[test]
    fn health_probe_classifies_healthy_v1_and_incompatible_fallbacks() {
        assert_eq!(
            classify_sidecar_health(200, "application/json", r#"{"healthy":true}"#),
            SidecarHealthProbe::Healthy
        );
        let html = classify_sidecar_health(
            200,
            "text/html",
            "<!doctype html><html><script src=\"boot.js\"></script>",
        );
        let SidecarHealthProbe::Incompatible(html_detail) = html else {
            panic!("HTML health fallback must be incompatible: {html:?}");
        };
        assert!(html_detail.contains("/global/health"));
        assert!(html_detail.contains("/api/info"));
        assert!(html_detail.contains(OPENCODE_BIN_ENV));

        let unauthorized = classify_sidecar_health(
            401,
            "application/json",
            r#"{"_tag":"UnauthorizedError","message":"Authentication required"}"#,
        );
        let SidecarHealthProbe::Incompatible(auth_detail) = unauthorized else {
            panic!("auth challenge must be incompatible: {unauthorized:?}");
        };
        assert!(auth_detail.contains("credentials"));
        assert!(auth_detail.contains(OPENCODE_BIN_ENV));

        assert_eq!(
            classify_sidecar_health(503, "text/plain", "starting"),
            SidecarHealthProbe::Pending("HTTP 503: starting".to_owned())
        );
    }

    #[test]
    fn api_info_probe_detects_v2_version_and_legacy_fallback() {
        assert_eq!(
            classify_api_info(
                200,
                "application/json",
                r#"{"version":"2.7.0","pid":1,"urls":[]}"#
            ),
            ApiInfoProbe::V2 {
                version: "2.7.0".to_owned()
            }
        );
        assert_eq!(
            classify_api_info(200, "text/html", "<!doctype html><html></html>"),
            ApiInfoProbe::NotV2
        );
        assert_eq!(
            classify_api_info(404, "application/json", "{}"),
            ApiInfoProbe::NotV2
        );
        assert!(matches!(
            classify_api_info(401, "application/json", "{}"),
            ApiInfoProbe::AuthFailed(_)
        ));
        assert!(matches!(
            classify_api_info(503, "text/plain", "starting"),
            ApiInfoProbe::Pending(_)
        ));
    }

    #[test]
    fn health_failure_detail_falls_back_to_last_probe_when_stderr_is_empty() {
        assert_eq!(
            sidecar_health_failure_detail("  \n", "HTTP 200: <!doctype html>"),
            "HTTP 200: <!doctype html>"
        );
        assert_eq!(
            sidecar_health_failure_detail("panic: bad config\n", "connection refused"),
            "panic: bad config"
        );
        assert_eq!(
            sidecar_health_failure_detail("", ""),
            "no diagnostic output from the sidecar"
        );
    }
}

impl super::OpencodeManager {
    /// Records the version reported by `/api/info` for the active binary.
    pub(super) fn record_version(&self, version: &str) {
        let normalized = normalize_version(version);
        if normalized.is_empty() {
            return;
        }
        *self
            .binary_version
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) =
            Some((self.settings.opencode_bin.clone(), normalized));
    }

    /// Returns the cached system binary version, starting one background `--version`
    /// probe on first use so health and status requests never block on the executable.
    pub fn detected_version(&self) -> Option<String> {
        if !self.settings.available {
            return None;
        }
        if let Some((path, version)) = self
            .binary_version
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
        {
            if path == &self.settings.opencode_bin {
                return Some(version.clone());
            }
        }
        if !self
            .version_probe_started
            .swap(true, std::sync::atomic::Ordering::SeqCst)
        {
            let binary = self.settings.opencode_bin.clone();
            let cache = std::sync::Arc::clone(&self.binary_version);
            thread::spawn(move || {
                if let Some(version) = binary_version(&binary) {
                    *cache
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((binary, version));
                }
            });
        }
        None
    }
}
