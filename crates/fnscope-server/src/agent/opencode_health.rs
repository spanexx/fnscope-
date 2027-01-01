//! OpenCode sidecar command construction and startup health classification.

use std::path::Path;
use std::process::Command;

use serde_json::Value;

use super::{clip_text, hide_console, OPENCODE_BIN_ENV, OPENCODE_PINNED_VERSION};

/// Builds the command line for one sidecar process, handling `.cmd` shims on Windows.
pub(super) fn sidecar_command(bin: &Path, port: u16) -> Command {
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
    command.args([
        "serve",
        "--hostname",
        "127.0.0.1",
        "--port",
        &port.to_string(),
    ]);
    hide_console(&mut command);
    command
}

/// Outcome of one `GET /global/health` probe against a starting sidecar.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum SidecarHealthProbe {
    /// A supported v1 sidecar answered 200 with `{"healthy":true}`.
    Healthy,
    /// The endpoint answered like a different server; waiting cannot fix this.
    Incompatible(String),
    /// Not ready yet; keep polling until the startup deadline.
    Pending(String),
}

/// Classifies one health probe so an incompatible binary fails fast with a real reason.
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
                "GET /global/health returned the OpenCode web UI HTML instead of health JSON; the configured binary appears to be an incompatible OpenCode version (fnscope requires OpenCode {OPENCODE_PINNED_VERSION}). Install the pinned OpenCode engine in AI Settings or point {OPENCODE_BIN_ENV} at a compatible binary"
            ));
        }
    }
    if status == 401 && body.contains("UnauthorizedError") {
        return SidecarHealthProbe::Incompatible(format!(
            "GET /global/health answered HTTP 401 authentication required; the configured binary appears to be an incompatible OpenCode v2 server (fnscope requires OpenCode {OPENCODE_PINNED_VERSION}). Install the pinned OpenCode engine in AI Settings or point {OPENCODE_BIN_ENV} at a compatible binary"
        ));
    }
    SidecarHealthProbe::Pending(format!("HTTP {status}: {}", clip_text(body, 200)))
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

#[cfg(test)]
mod tests {
    use super::super::{OPENCODE_BIN_ENV, OPENCODE_PINNED_VERSION};
    use super::*;

    #[test]
    fn health_probe_classifies_healthy_v1_and_incompatible_v2_responses() {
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
        assert!(html_detail.contains(OPENCODE_PINNED_VERSION));
        assert!(html_detail.contains(OPENCODE_BIN_ENV));

        let unauthorized = classify_sidecar_health(
            401,
            "application/json",
            r#"{"_tag":"UnauthorizedError","message":"Authentication required"}"#,
        );
        let SidecarHealthProbe::Incompatible(auth_detail) = unauthorized else {
            panic!("v2 auth challenge must be incompatible: {unauthorized:?}");
        };
        assert!(auth_detail.contains("v2"));
        assert!(auth_detail.contains(OPENCODE_PINNED_VERSION));

        assert_eq!(
            classify_sidecar_health(503, "text/plain", "starting"),
            SidecarHealthProbe::Pending("HTTP 503: starting".to_owned())
        );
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
