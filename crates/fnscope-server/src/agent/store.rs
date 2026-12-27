//! Persistence and projection for agent scopes and their append-only event log.
//!
//! The event log is authoritative for new scopes. Historical turns have only
//! `assistant_messages.actions_json`, so the projection below renders the same
//! event view without rewriting the archive.

use fnscope_store::{AgentEvent, AgentScope, Store};
use serde::Serialize;
use serde_json::{json, Value};

/// Most historical actions projected from one archived turn.
const MAX_PROJECTED_ACTIONS: usize = 64;
/// Longest argument preview kept in a projected event.
const MAX_ARGS_PREVIEW: usize = 600;

/// One persisted or projected event as the browser reads it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScopeEventView {
    /// Monotonic per-scope seq.
    pub seq: i64,
    /// Canonical event kind, e.g. `Observation`.
    pub kind: String,
    /// Tool call this event belongs to, when any.
    pub call_id: Option<String>,
    /// Event payload.
    pub payload: Value,
    /// Creation instant; empty for a projection.
    pub created_at: String,
}

/// Scope metadata returned alongside its events.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentScopeView {
    pub id: String,
    pub session_id: String,
    pub assistant_seq: i64,
    pub parent_scope_id: Option<String>,
    pub mode: String,
    pub status: String,
    pub title: String,
    pub opened_at: String,
    pub sealed_at: Option<String>,
    pub seal_reason: Option<String>,
}

impl From<&AgentScope> for AgentScopeView {
    fn from(scope: &AgentScope) -> Self {
        Self {
            id: scope.id.clone(),
            session_id: scope.session_id.clone(),
            assistant_seq: scope.assistant_seq,
            parent_scope_id: scope.parent_scope_id.clone(),
            mode: scope.mode.clone(),
            status: scope.status.clone(),
            title: scope.title.clone(),
            opened_at: scope.opened_at.clone(),
            sealed_at: scope.sealed_at.clone(),
            seal_reason: scope.seal_reason.clone(),
        }
    }
}

/// Body of the per-scope event route.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScopeEventsResponse {
    pub scope_id: String,
    /// Durable turn that owns this scope, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// True when the events are derived from historical `actions_json`.
    pub projected: bool,
    pub events: Vec<ScopeEventView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<AgentScopeView>,
}

/// Parses the primary scope id `s<assistantSeq>`; child ids contain a dot.
pub fn parse_primary_scope_seq(scope_id: &str) -> Option<i64> {
    let rest = scope_id.strip_prefix('s')?;
    if rest.is_empty() || rest.contains('.') {
        return None;
    }
    rest.parse::<i64>().ok().filter(|seq| *seq > 0)
}

/// Loads persisted events, or projects the archived actions when none exist.
pub fn load_scope_events(
    store: &Store,
    session_id: &str,
    scope_id: &str,
    after_seq: i64,
) -> anyhow::Result<ScopeEventsResponse> {
    let scope = store.get_agent_scope(session_id, scope_id)?;
    let stored = store.list_agent_events(session_id, scope_id, after_seq)?;
    if scope.is_some() || !stored.is_empty() {
        return Ok(ScopeEventsResponse {
            scope_id: scope_id.to_owned(),
            turn_id: None,
            projected: false,
            events: stored.into_iter().map(event_view).collect(),
            scope: scope.as_ref().map(AgentScopeView::from),
        });
    }

    let Some(assistant_seq) = parse_primary_scope_seq(scope_id) else {
        return Ok(ScopeEventsResponse {
            scope_id: scope_id.to_owned(),
            turn_id: None,
            projected: false,
            events: Vec::new(),
            scope: None,
        });
    };
    let Some(message) = store.get_assistant_message(session_id, assistant_seq)? else {
        return Ok(ScopeEventsResponse {
            scope_id: scope_id.to_owned(),
            turn_id: None,
            projected: false,
            events: Vec::new(),
            scope: None,
        });
    };
    let projected = project_actions(
        scope_id,
        assistant_seq,
        &message.status,
        message.actions_json.as_deref(),
    );
    Ok(ScopeEventsResponse {
        scope_id: scope_id.to_owned(),
        turn_id: None,
        projected: !projected.is_empty(),
        events: projected,
        scope: None,
    })
}

fn event_view(event: AgentEvent) -> ScopeEventView {
    ScopeEventView {
        seq: event.seq,
        kind: event.kind,
        call_id: event.call_id,
        payload: serde_json::from_str(&event.payload_json).unwrap_or(Value::Null),
        created_at: event.created_at,
    }
}

/// Projects one archived actions array into the same event shape as a live scope.
pub fn project_actions(
    scope_id: &str,
    assistant_seq: i64,
    status: &str,
    actions_json: Option<&str>,
) -> Vec<ScopeEventView> {
    let Some(raw) = actions_json.map(str::trim).filter(|raw| !raw.is_empty()) else {
        return Vec::new();
    };
    let Ok(Value::Array(actions)) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let sealed = status == "complete" || status == "interrupted";
    let mut events = Vec::new();
    let mut push = |kind: &str, call_id: Option<String>, payload: Value| {
        events.push(ScopeEventView {
            seq: events.len() as i64 + 1,
            kind: kind.to_owned(),
            call_id,
            payload,
            created_at: String::new(),
        });
    };
    push(
        "ScopeOpened",
        None,
        json!({
            "scopeId": scope_id,
            "assistantSeq": assistant_seq,
            "mode": "build",
            "title": "Execution Scope",
        }),
    );
    for (index, action) in actions.iter().take(MAX_PROJECTED_ACTIONS).enumerate() {
        let verb = action
            .get("verb")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let name = action
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let tool = format!("{verb}.{name}");
        let call_id = format!("projected-{}", index + 1);
        let args = action.get("args").cloned().unwrap_or_else(|| json!({}));
        let reason = action
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or_default();
        push(
            "ActionProposed",
            Some(call_id.clone()),
            json!({
                "callId": call_id,
                "tool": tool,
                "argsPreview": preview(&args),
                "risk": "unknown",
                "reason": reason,
            }),
        );
        if status == "awaiting_confirmation" {
            push(
                "PermissionAsked",
                Some(call_id.clone()),
                json!({
                    "callId": call_id,
                    "action": tool,
                    "resources": [],
                    "preview": preview(&args),
                }),
            );
        } else if status == "interrupted" {
            push(
                "ActionFailed",
                Some(call_id.clone()),
                json!({
                    "callId": call_id,
                    "error": "interrupted before completion",
                    "retryable": false,
                }),
            );
        } else {
            push(
                "Observation",
                Some(call_id.clone()),
                json!({
                    "callId": call_id,
                    "ok": status == "complete",
                    "summary": if reason.is_empty() { tool } else { reason.to_owned() },
                    "simulated": false,
                    "durationMs": Value::Null,
                }),
            );
        }
    }
    if sealed {
        push(
            "ScopeSealed",
            None,
            json!({ "reason": if status == "interrupted" { "interrupted" } else { "final" } }),
        );
    }
    events
}

/// Compact JSON preview for an action card.
fn preview(value: &Value) -> String {
    let mut text = value.to_string();
    if text.chars().count() > MAX_ARGS_PREVIEW {
        text = text.chars().take(MAX_ARGS_PREVIEW - 1).collect::<String>() + "…";
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primary_scope_ids_parse_but_child_ids_do_not() {
        assert_eq!(parse_primary_scope_seq("s2"), Some(2));
        assert_eq!(parse_primary_scope_seq("s104"), Some(104));
        assert_eq!(parse_primary_scope_seq("s2.1"), None);
        assert_eq!(parse_primary_scope_seq("s0"), None);
        assert_eq!(parse_primary_scope_seq("s"), None);
        assert_eq!(parse_primary_scope_seq("m2"), None);
    }

    #[test]
    fn archived_actions_project_into_the_live_event_shape() {
        let raw = r#"[{"verb":"ui","action":"switchView","args":{"view":"map"},"reason":"Show the map"},{"verb":"terminal","action":"run","args":{"command":"echo hi"}}]"#;
        let events = project_actions("s2", 2, "complete", Some(raw));
        let kinds: Vec<&str> = events.iter().map(|event| event.kind.as_str()).collect();
        assert_eq!(
            kinds,
            [
                "ScopeOpened",
                "ActionProposed",
                "Observation",
                "ActionProposed",
                "Observation",
                "ScopeSealed"
            ]
        );
        assert_eq!(events[0].payload["assistantSeq"], 2);
        assert_eq!(events[1].payload["tool"], "ui.switchView");
        assert_eq!(events[1].payload["reason"], "Show the map");
        assert_eq!(events[2].call_id.as_deref(), Some("projected-1"));
        assert_eq!(events[2].payload["ok"], true);
        assert_eq!(events[5].payload["reason"], "final");
    }

    #[test]
    fn a_pending_action_projects_a_permission_question_not_an_observation() {
        let raw = r#"[{"verb":"terminal","action":"run","args":{"command":"npm test"}}]"#;
        let events = project_actions("s4", 4, "awaiting_confirmation", Some(raw));
        let kinds: Vec<&str> = events.iter().map(|event| event.kind.as_str()).collect();
        assert_eq!(kinds, ["ScopeOpened", "ActionProposed", "PermissionAsked"]);
        assert_eq!(events[2].payload["action"], "terminal.run");
    }

    #[test]
    fn malformed_or_missing_actions_project_nothing() {
        assert!(project_actions("s2", 2, "complete", None).is_empty());
        assert!(project_actions("s2", 2, "complete", Some("not-json")).is_empty());
        assert!(project_actions("s2", 2, "complete", Some("{}")).is_empty());
    }
}
