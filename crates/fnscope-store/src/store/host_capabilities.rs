//! Era B host-capability consent policy, per-app allow/deny matching and audit log (schema 42).
//!
//! This module owns the policy/consent boundary only. Actual OS screen capture, input injection
//! and accessibility automation remain `NOT PRESENT` behind this capability gate.

use anyhow::{bail, Result};
use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::*;

/// Supported Era B host capabilities.
pub const HOST_CAPABILITY_SCREEN_CAPTURE: &str = "screen_capture";
/// Synthetic mouse/keyboard input capability.
pub const HOST_CAPABILITY_INPUT_INJECTION: &str = "input_injection";
/// Accessibility / UI-automation capability.
pub const HOST_CAPABILITY_ACCESSIBILITY: &str = "accessibility";

/// Durable consent and per-app allow/deny policy for Era B host capabilities.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HostCapabilityPolicy {
    /// Default decision for apps not named by either list: `deny` or `allow`.
    pub default_consent: String,
    /// Per-app allow patterns (exact app id or trailing `*` prefix).
    pub allow_apps: Vec<String>,
    /// Per-app deny patterns; deny always wins over allow.
    pub deny_apps: Vec<String>,
    /// Screen capture capability enabled flag (default false).
    pub screen_capture: bool,
    /// Input injection capability enabled flag (default false).
    pub input_injection: bool,
    /// Accessibility capability enabled flag (default false).
    pub accessibility: bool,
    /// Global kill switch: when true every capability is denied.
    pub kill_switch: bool,
    /// Last update instant.
    pub updated_at: String,
}

impl Default for HostCapabilityPolicy {
    fn default() -> Self {
        Self {
            default_consent: "deny".to_owned(),
            allow_apps: Vec::new(),
            deny_apps: Vec::new(),
            screen_capture: false,
            input_injection: false,
            accessibility: false,
            kill_switch: false,
            updated_at: String::new(),
        }
    }
}

/// One audited host-capability authorization decision.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HostCapabilityAudit {
    /// Stable `hca_<hex>` audit id.
    pub id: String,
    /// Capability checked.
    pub capability: String,
    /// Target app id supplied by caller.
    pub app_id: String,
    /// `allow` or `deny`.
    pub decision: String,
    /// Why the policy allowed or denied.
    pub reason: String,
    /// Creation instant.
    pub created_at: String,
}

/// Result of evaluating and auditing one host-capability request.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HostCapabilityAuthorization {
    /// Whether policy allows the capability for this app.
    pub allowed: bool,
    /// Capability checked.
    pub capability: String,
    /// Target app id.
    pub app_id: String,
    /// Policy reason.
    pub reason: String,
    /// Audit row id.
    pub audit_id: String,
    /// Always `not_present` in Wave 6: policy seam only, no OS execution.
    pub host_execution: String,
}

impl HostCapabilityPolicy {
    fn normalized(mut self, now: &str) -> Self {
        self.default_consent = if self.default_consent.trim().eq_ignore_ascii_case("allow") {
            "allow".to_owned()
        } else {
            "deny".to_owned()
        };
        self.allow_apps = normalize_app_patterns(&self.allow_apps);
        self.deny_apps = normalize_app_patterns(&self.deny_apps);
        self.updated_at = now.to_owned();
        self
    }

    /// True when the capability flag is explicitly enabled on this policy.
    pub fn capability_enabled(&self, capability: &str) -> bool {
        match normalize_capability(capability).as_deref() {
            Some(HOST_CAPABILITY_SCREEN_CAPTURE) => self.screen_capture,
            Some(HOST_CAPABILITY_INPUT_INJECTION) => self.input_injection,
            Some(HOST_CAPABILITY_ACCESSIBILITY) => self.accessibility,
            _ => false,
        }
    }
}

/// Normalizes capability spellings (`inputInjection`, `input-injection`, `input_injection`).
pub fn normalize_capability(capability: &str) -> Option<String> {
    let snake = capability
        .trim()
        .chars()
        .map(|ch| {
            if ch == '-' || ch == ' ' {
                '_'
            } else {
                ch.to_ascii_lowercase()
            }
        })
        .collect::<String>();
    let snake = if snake == "inputinjection" || snake == "inputinject" {
        HOST_CAPABILITY_INPUT_INJECTION.to_owned()
    } else if snake == "screencapture" || snake == "screen" {
        HOST_CAPABILITY_SCREEN_CAPTURE.to_owned()
    } else if snake == "accessibility" || snake == "a11y" {
        HOST_CAPABILITY_ACCESSIBILITY.to_owned()
    } else if snake == "inputinjection" {
        HOST_CAPABILITY_INPUT_INJECTION.to_owned()
    } else {
        snake
    };
    matches!(
        snake.as_str(),
        HOST_CAPABILITY_SCREEN_CAPTURE
            | HOST_CAPABILITY_INPUT_INJECTION
            | HOST_CAPABILITY_ACCESSIBILITY
    )
    .then_some(snake)
}

fn normalize_app_patterns(patterns: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for pattern in patterns {
        let normalized = pattern.trim().to_ascii_lowercase();
        if normalized.is_empty() || normalized.len() > 128 {
            continue;
        }
        if !out.contains(&normalized) {
            out.push(normalized);
        }
    }
    out.truncate(256);
    out
}

/// Matches an app id against a pattern: exact case-insensitive or trailing `*` prefix.
pub fn app_matches_pattern(app_id: &str, pattern: &str) -> bool {
    let app = app_id.trim().to_ascii_lowercase();
    let pattern = pattern.trim().to_ascii_lowercase();
    if app.is_empty() || pattern.is_empty() {
        return false;
    }
    if let Some(prefix) = pattern.strip_suffix('*') {
        app.starts_with(prefix)
    } else {
        app == pattern
    }
}

fn matches_any(app_id: &str, patterns: &[String]) -> bool {
    patterns
        .iter()
        .any(|pattern| app_matches_pattern(app_id, pattern))
}

/// Evaluates a policy for one app and capability. Deny list always wins; an allow list is
/// required when non-empty, otherwise `defaultConsent` applies.
pub fn evaluate_host_capability(
    policy: &HostCapabilityPolicy,
    app_id: &str,
    capability: &str,
) -> Result<(bool, String)> {
    let Some(capability) = normalize_capability(capability) else {
        bail!("unknown host capability: {capability}");
    };
    let app_id = app_id.trim();
    if app_id.is_empty() {
        bail!("appId is required");
    }
    if policy.kill_switch {
        return Ok((
            false,
            "global host-capability kill switch is engaged".to_owned(),
        ));
    }
    if !policy.capability_enabled(&capability) {
        return Ok((
            false,
            format!("capability `{capability}` is disabled by policy"),
        ));
    }
    if matches_any(app_id, &policy.deny_apps) {
        return Ok((false, format!("app `{app_id}` is on the per-app deny list")));
    }
    if !policy.allow_apps.is_empty() {
        return if matches_any(app_id, &policy.allow_apps) {
            Ok((
                true,
                format!("app `{app_id}` matches the per-app allow list for `{capability}`"),
            ))
        } else {
            Ok((
                false,
                format!("app `{app_id}` is not on the per-app allow list for `{capability}`"),
            ))
        };
    }
    if policy.default_consent == "allow" {
        Ok((
            true,
            format!("default consent allows `{capability}` for apps without a list match"),
        ))
    } else {
        Ok((
            false,
            format!("default consent denies `{capability}` for apps without a list match"),
        ))
    }
}

impl Store {
    /// Reads the singleton Era B host-capability policy, or the safe default when unset.
    pub fn get_host_capability_policy(&self) -> Result<HostCapabilityPolicy> {
        let connection = self.lock();
        get_host_policy_in(&connection)
    }

    /// Validates, normalizes and persists the singleton host-capability policy.
    pub fn set_host_capability_policy(
        &self,
        policy: &HostCapabilityPolicy,
    ) -> Result<HostCapabilityPolicy> {
        let now = Utc::now().to_rfc3339();
        let normalized = policy.clone().normalized(&now);
        let allow_json = serde_json::to_string(&normalized.allow_apps)?;
        let deny_json = serde_json::to_string(&normalized.deny_apps)?;
        let connection = self.lock();
        connection.execute(
            "INSERT INTO host_capability_policy
             (id, default_consent, allow_apps_json, deny_apps_json, screen_capture,
              input_injection, accessibility, kill_switch, updated_at)
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET
                 default_consent = excluded.default_consent,
                 allow_apps_json = excluded.allow_apps_json,
                 deny_apps_json = excluded.deny_apps_json,
                 screen_capture = excluded.screen_capture,
                 input_injection = excluded.input_injection,
                 accessibility = excluded.accessibility,
                 kill_switch = excluded.kill_switch,
                 updated_at = excluded.updated_at",
            params![
                normalized.default_consent,
                allow_json,
                deny_json,
                if normalized.screen_capture { 1 } else { 0 },
                if normalized.input_injection { 1 } else { 0 },
                if normalized.accessibility { 1 } else { 0 },
                if normalized.kill_switch { 1 } else { 0 },
                now
            ],
        )?;
        Ok(normalized)
    }

    /// Evaluates and audits one host-capability request. Host execution stays `not_present`.
    pub fn authorize_host_capability(
        &self,
        app_id: &str,
        capability: &str,
    ) -> Result<HostCapabilityAuthorization> {
        let capability = normalize_capability(capability)
            .ok_or_else(|| anyhow::anyhow!("unknown host capability: {capability}"))?;
        let policy = self.get_host_capability_policy()?;
        let (allowed, reason) = evaluate_host_capability(&policy, app_id, &capability)?;
        let now = Utc::now().to_rfc3339();
        let id = new_assistant_id("hca");
        let decision = if allowed { "allow" } else { "deny" };
        let connection = self.lock();
        connection.execute(
            "INSERT INTO host_capability_audit (id, capability, app_id, decision, reason, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, capability, app_id.trim(), decision, reason, now],
        )?;
        Ok(HostCapabilityAuthorization {
            allowed,
            capability,
            app_id: app_id.trim().to_owned(),
            reason,
            audit_id: id,
            host_execution: "not_present".to_owned(),
        })
    }

    /// Lists host-capability audit entries newest-first.
    pub fn list_host_capability_audit(&self, limit: usize) -> Result<Vec<HostCapabilityAudit>> {
        let limit = limit.clamp(1, 500) as i64;
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, capability, app_id, decision, reason, created_at
             FROM host_capability_audit ORDER BY created_at DESC, id DESC LIMIT ?1",
        )?;
        let rows = statement.query_map(params![limit], |row| {
            Ok(HostCapabilityAudit {
                id: row.get(0)?,
                capability: row.get(1)?,
                app_id: row.get(2)?,
                decision: row.get(3)?,
                reason: row.get(4)?,
                created_at: row.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
}

fn get_host_policy_in(connection: &rusqlite::Connection) -> Result<HostCapabilityPolicy> {
    let row: Option<(String, String, String, i64, i64, i64, i64, String)> = connection
        .query_row(
            "SELECT default_consent, allow_apps_json, deny_apps_json, screen_capture,
                    input_injection, accessibility, kill_switch, updated_at
             FROM host_capability_policy WHERE id = 1",
            [],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                ))
            },
        )
        .optional()?;
    let Some((
        default_consent,
        allow_json,
        deny_json,
        screen_capture,
        input_injection,
        accessibility,
        kill_switch,
        updated_at,
    )) = row
    else {
        return Ok(HostCapabilityPolicy::default());
    };
    Ok(HostCapabilityPolicy {
        default_consent,
        allow_apps: serde_json::from_str(&allow_json).unwrap_or_default(),
        deny_apps: serde_json::from_str(&deny_json).unwrap_or_default(),
        screen_capture: screen_capture != 0,
        input_injection: input_injection != 0,
        accessibility: accessibility != 0,
        kill_switch: kill_switch != 0,
        updated_at,
    })
}
