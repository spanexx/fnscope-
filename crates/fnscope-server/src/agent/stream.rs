//! In-process broadcast of persisted agent events to attached SSE clients.

use fnscope_agent::AgentEvent as LiveAgentEvent;
use fnscope_store::AgentEvent;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use tokio::sync::broadcast;

/// Live scope-to-turn bindings for frames that belong to an owned turn.
fn scope_turns() -> &'static Mutex<HashMap<String, String>> {
    static SCOPE_TURNS: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    SCOPE_TURNS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn scope_key(session_id: &str, scope_id: &str) -> String {
    format!("{session_id}\n{scope_id}")
}

/// Associates a conversation scope with the durable turn that owns its events.
pub fn bind_scope_turn(session_id: &str, scope_id: &str, turn_id: &str) {
    scope_turns()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(scope_key(session_id, scope_id), turn_id.to_owned());
}

/// Drops a finished turn's live frame binding.
pub fn unbind_scope_turn(session_id: &str, scope_id: &str) {
    scope_turns()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .remove(&scope_key(session_id, scope_id));
}

/// Finds the owning turn id for one scope, inheriting a parent turn for child scopes.
fn turn_id_for_scope(session_id: &str, scope_id: &str) -> Option<String> {
    let lookup = scope_turns()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(turn_id) = lookup.get(&scope_key(session_id, scope_id)) {
        return Some(turn_id.clone());
    }
    let (parent, _) = scope_id.split_once('.')?;
    lookup.get(&scope_key(session_id, parent)).cloned()
}

/// One event as the SSE/UI sees it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamEvent {
    /// Assistant session that owns the execution scope (filters cross-project tabs).
    pub session_id: String,
    pub scope_id: String,
    /// Durable turn that owns this event, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    pub seq: i64,
    pub kind: String,
    pub call_id: Option<String>,
    pub payload: serde_json::Value,
    pub created_at: String,
}

impl StreamEvent {
    /// Builds one wire frame bound to its owning assistant session.
    pub fn from_event(session_id: &str, event: &AgentEvent) -> Self {
        Self {
            session_id: session_id.to_owned(),
            scope_id: event.scope_id.clone(),
            turn_id: turn_id_for_scope(session_id, &event.scope_id),
            seq: event.seq,
            kind: event.kind.clone(),
            call_id: event.call_id.clone(),
            payload: serde_json::from_str(&event.payload_json).unwrap_or(serde_json::Value::Null),
            created_at: event.created_at.clone(),
        }
    }
}

impl StreamEvent {
    /// Builds a live-only frame that has no persisted row or durable seq; the
    /// owning session keeps transient thoughts out of other projects' streams.
    pub fn transient(session_id: &str, scope_id: &str, event: &LiveAgentEvent) -> Self {
        Self {
            session_id: session_id.to_owned(),
            scope_id: scope_id.to_owned(),
            turn_id: turn_id_for_scope(session_id, scope_id),
            seq: 0,
            kind: event.kind().to_owned(),
            call_id: event.call_id().map(str::to_owned),
            payload: event.payload(),
            created_at: chrono::Utc::now().to_rfc3339(),
        }
    }
}

fn bus() -> &'static broadcast::Sender<StreamEvent> {
    static BUS: OnceLock<broadcast::Sender<StreamEvent>> = OnceLock::new();
    BUS.get_or_init(|| {
        let (sender, _) = broadcast::channel(512);
        sender
    })
}

/// Live SSE response counts keyed by assistant session.
///
/// The run sink subscribes directly to the bus and must not count: only an
/// HTTP stream for that session means a human can receive and answer its
/// approval prompt. A stream attached for another session never makes prompts
/// in this session look answerable.
fn sse_clients() -> &'static Mutex<HashMap<String, usize>> {
    static SSE_CLIENTS: OnceLock<Mutex<HashMap<String, usize>>> = OnceLock::new();
    SSE_CLIENTS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn sse_clients_lock() -> std::sync::MutexGuard<'static, HashMap<String, usize>> {
    sse_clients()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Keeps one SSE connection counted for its assistant session while the
/// response stream lives.
///
/// The guard is moved into the stream closure so dropping the response (client
/// disconnect) decrements the session count; dropping the handler's locals
/// would not, because the response is returned before the connection ends.
pub struct SseClientGuard {
    session_id: String,
}

impl SseClientGuard {
    fn attach(session_id: &str) -> Self {
        *sse_clients_lock().entry(session_id.to_owned()).or_insert(0) += 1;
        Self {
            session_id: session_id.to_owned(),
        }
    }
}

impl Drop for SseClientGuard {
    fn drop(&mut self) {
        let mut clients = sse_clients_lock();
        if let Some(count) = clients.get_mut(&self.session_id) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                clients.remove(&self.session_id);
            }
        }
    }
}

/// Registers one attached SSE client for `session_id` until the guard drops.
pub fn attach_sse_client(session_id: &str) -> SseClientGuard {
    SseClientGuard::attach(session_id)
}

/// True when at least one UI stream can answer a prompt for `session_id`.
pub fn has_live_sse_client(session_id: &str) -> bool {
    sse_clients_lock()
        .get(session_id)
        .is_some_and(|count| *count > 0)
}

/// Serializes tests that observe or change the process-global SSE client count.
#[cfg(test)]
pub(crate) fn test_sse_lock() -> std::sync::MutexGuard<'static, ()> {
    static SSE_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    SSE_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Publishes one persisted event scoped to its assistant session. No subscribers is not an error.
pub fn publish(session_id: &str, event: &AgentEvent) {
    let _ = bus().send(StreamEvent::from_event(session_id, event));
}

/// Publishes one live-only event without writing it to the durable log.
pub fn publish_transient(session_id: &str, scope_id: &str, event: &LiveAgentEvent) {
    let _ = bus().send(StreamEvent::transient(session_id, scope_id, event));
}

/// Tells attached tabs that a session's pending-input inbox changed.
pub fn publish_inbox_changed(session_id: &str, pending: usize) {
    let _ = bus().send(StreamEvent {
        session_id: session_id.to_owned(),
        scope_id: String::new(),
        turn_id: None,
        seq: 0,
        kind: "InboxChanged".to_owned(),
        call_id: None,
        payload: serde_json::json!({ "pending": pending }),
        created_at: chrono::Utc::now().to_rfc3339(),
    });
}

/// Subscribes to the live event feed.
pub fn subscribe() -> broadcast::Receiver<StreamEvent> {
    bus().subscribe()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persisted_events_convert_to_camel_case_stream_frames() {
        let event = AgentEvent {
            id: "ae_1".to_owned(),
            scope_id: "s2".to_owned(),
            seq: 4,
            kind: "Observation".to_owned(),
            call_id: Some("call-1".to_owned()),
            payload_json: r#"{"ok":true}"#.to_owned(),
            created_at: "now".to_owned(),
        };
        let frame = StreamEvent::from_event("as_test", &event);
        assert_eq!(frame.session_id, "as_test");
        assert_eq!(frame.scope_id, "s2");
        assert_eq!(frame.seq, 4);
        assert_eq!(frame.payload["ok"], true);
        let json = serde_json::to_value(&frame).expect("serialize");
        assert_eq!(json["sessionId"], "as_test");
        assert_eq!(json["scopeId"], "s2");
        assert_eq!(json["callId"], "call-1");
    }

    #[test]
    fn bound_scope_turns_tag_persisted_transient_and_child_frames() {
        let session = format!("as_turn_stream_{}", std::process::id());
        bind_scope_turn(&session, "s7", "trn_bound");
        let persisted = AgentEvent {
            id: "ae_bound".to_owned(),
            scope_id: "s7".to_owned(),
            seq: 1,
            kind: "ScopeOpened".to_owned(),
            call_id: None,
            payload_json: "{}".to_owned(),
            created_at: "now".to_owned(),
        };
        let frame = StreamEvent::from_event(&session, &persisted);
        assert_eq!(frame.turn_id.as_deref(), Some("trn_bound"));
        assert_eq!(
            serde_json::to_value(&frame).expect("serialize")["turnId"],
            "trn_bound"
        );
        let transient = StreamEvent::transient(
            &session,
            "s7.1",
            &LiveAgentEvent::ThoughtDelta {
                step: 1,
                text: "live".to_owned(),
            },
        );
        assert_eq!(transient.turn_id.as_deref(), Some("trn_bound"));
        unbind_scope_turn(&session, "s7");
        assert_eq!(StreamEvent::from_event(&session, &persisted).turn_id, None);
    }

    #[test]
    fn sse_client_guard_counts_attached_streams_per_session_until_dropped() {
        let _lock = test_sse_lock();
        let session = format!("as_stream_count_{}", std::process::id());
        let foreign = format!("as_stream_foreign_{}", std::process::id());
        let before = sse_clients_lock().get(&session).copied().unwrap_or(0);
        {
            let _first = attach_sse_client(&session);
            let _second = attach_sse_client(&session);
            assert_eq!(
                sse_clients_lock().get(&session).copied().unwrap_or(0),
                before + 2
            );
            assert!(has_live_sse_client(&session));
            // Another session's stream must not make this session answerable.
            assert!(!has_live_sse_client(&foreign));
        }
        assert!(!sse_clients_lock().contains_key(&session));
        assert!(!has_live_sse_client(&session));
    }

    #[test]
    fn transient_thought_frames_are_live_only_and_carry_no_persisted_seq() {
        let event = fnscope_agent::AgentEvent::ThoughtDelta {
            step: 2,
            text: "partial thought".to_owned(),
        };
        let frame = StreamEvent::transient("as_test", "s3", &event);
        assert_eq!(frame.session_id, "as_test");
        assert_eq!(frame.scope_id, "s3");
        assert_eq!(frame.seq, 0);
        assert_eq!(frame.kind, "ThoughtDelta");
        assert_eq!(frame.payload["step"], 2);
        assert_eq!(frame.payload["text"], "partial thought");
    }
}
