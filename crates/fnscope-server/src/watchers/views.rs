//! Browser-facing watcher profile bodies and serialized views.

use super::types::DEFAULT_WATCHER_TOOLS;
use fnscope_store::{WatcherProfile, WatcherScopeState};
use serde::Deserialize;
use serde_json::json;

/// Request body shared by profile create and update.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatcherProfileBody {
    /// Display name.
    #[serde(default)]
    pub name: Option<String>,
    /// Engine id; empty means the active engine.
    #[serde(default)]
    pub engine_id: Option<String>,
    /// Model override.
    #[serde(default)]
    pub model: Option<String>,
    /// Thinking variant.
    #[serde(default)]
    pub thinking: Option<String>,
    /// Standing instructions.
    #[serde(default)]
    pub instructions: Option<String>,
    /// Allowed tools, stored as JSON.
    #[serde(default)]
    pub allowed_tools: Option<Vec<String>>,
    /// nudge | auto_continue | audit_only.
    #[serde(default)]
    pub mode: Option<String>,
    /// Seconds before auto-continue; stored now, used by the next item.
    #[serde(default)]
    pub countdown_seconds: Option<i64>,
    /// Pause the countdown on human activity.
    #[serde(default)]
    pub presence_aware: Option<bool>,
    /// Hard cap on consecutive automatic turns.
    #[serde(default)]
    pub max_consecutive_turns: Option<i64>,
}

/// One profile serialized for the browser with tools as a real array.
pub fn profile_view(profile: &WatcherProfile) -> serde_json::Value {
    json!({
        "id": profile.id,
        "name": profile.name,
        "enabled": profile.enabled,
        "builtin": fnscope_model::is_builtin_watcher_id(&profile.id),
        "engineId": profile.engine_id,
        "model": profile.model,
        "thinking": profile.thinking,
        "instructions": profile.instructions,
        "allowedTools": serde_json::from_str::<Vec<String>>(&profile.allowed_tools_json)
            .unwrap_or_default(),
        "mode": profile.mode,
        "countdownSeconds": profile.countdown_seconds,
        "presenceAware": profile.presence_aware,
        "maxConsecutiveTurns": profile.max_consecutive_turns,
        "sessionPolicy": profile.session_policy,
        "createdAt": profile.created_at,
        "updatedAt": profile.updated_at,
    })
}

/// Stored tools JSON from a request list, defaulting to the read-only set.
pub fn tools_json(tools: Option<&[String]>) -> String {
    let list: Vec<String> = tools.map(|tools| tools.to_vec()).unwrap_or_else(|| {
        DEFAULT_WATCHER_TOOLS
            .iter()
            .map(|tool| (*tool).to_owned())
            .collect()
    });
    serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_owned())
}

/// One scope row with its profile and project state.
pub fn scope_watcher_view(
    profile: &WatcherProfile,
    state: Option<&WatcherScopeState>,
) -> serde_json::Value {
    json!({
        "profile": profile_view(profile),
        "enabled": state.map(|state| state.enabled).unwrap_or(false),
        "lastSessionId": state.and_then(|state| state.last_session_id.clone()),
        "consecutiveTurns": state.map(|state| state.consecutive_turns).unwrap_or(0),
        "lastFinding": state.and_then(|state| state.last_finding.clone()),
    })
}
