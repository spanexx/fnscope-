//! In-process broadcast of persisted agent events to attached SSE clients.

use fnscope_agent::AgentEvent as LiveAgentEvent;
use fnscope_store::AgentEvent;
use serde::Serialize;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;
use tokio::sync::broadcast;

/// One event as the SSE/UI sees it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamEvent {
    /// Assistant session that owns the execution scope (filters cross-project tabs).
    pub session_id: String,
    pub scope_id: String,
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

/// Count of live SSE responses attached to `/assistant/stream`.
///
/// The run sink subscribes directly to the bus and must not count: only an
/// HTTP stream means a human can receive and answer an approval prompt.
static SSE_CLIENTS: AtomicUsize = AtomicUsize::new(0);

/// Keeps one SSE connection counted for as long as its response stream lives.
///
/// The guard is moved into the stream closure so dropping the response (client
/// disconnect) decrements the count; dropping the handler's locals would not,
/// because the response is returned before the connection ends.
pub struct SseClientGuard;

impl SseClientGuard {
    fn attach() -> Self {
        SSE_CLIENTS.fetch_add(1, Ordering::SeqCst);
        Self
    }
}

impl Drop for SseClientGuard {
    fn drop(&mut self) {
        SSE_CLIENTS.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Registers one attached SSE client until the returned guard is dropped.
pub fn attach_sse_client() -> SseClientGuard {
    SseClientGuard::attach()
}

/// True when at least one UI stream is attached to receive approval prompts.
pub fn has_live_sse_client() -> bool {
    SSE_CLIENTS.load(Ordering::SeqCst) > 0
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
    fn sse_client_guard_counts_attached_streams_until_dropped() {
        let _lock = test_sse_lock();
        let before = SSE_CLIENTS.load(Ordering::SeqCst);
        {
            let _first = attach_sse_client();
            let _second = attach_sse_client();
            assert_eq!(SSE_CLIENTS.load(Ordering::SeqCst), before + 2);
        }
        assert_eq!(SSE_CLIENTS.load(Ordering::SeqCst), before);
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
