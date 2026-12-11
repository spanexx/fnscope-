//! In-process broadcast of persisted agent events to attached SSE clients.

use fnscope_store::AgentEvent;
use serde::Serialize;
use std::sync::OnceLock;
use tokio::sync::broadcast;

/// One event as the SSE/UI sees it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamEvent {
    pub scope_id: String,
    pub seq: i64,
    pub kind: String,
    pub call_id: Option<String>,
    pub payload: serde_json::Value,
    pub created_at: String,
}

impl From<&AgentEvent> for StreamEvent {
    fn from(event: &AgentEvent) -> Self {
        Self {
            scope_id: event.scope_id.clone(),
            seq: event.seq,
            kind: event.kind.clone(),
            call_id: event.call_id.clone(),
            payload: serde_json::from_str(&event.payload_json).unwrap_or(serde_json::Value::Null),
            created_at: event.created_at.clone(),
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

/// Publishes one persisted event. No subscribers is not an error.
pub fn publish(event: &AgentEvent) {
    let _ = bus().send(StreamEvent::from(event));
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
        let frame = StreamEvent::from(&event);
        assert_eq!(frame.scope_id, "s2");
        assert_eq!(frame.seq, 4);
        assert_eq!(frame.payload["ok"], true);
        let json = serde_json::to_value(&frame).expect("serialize");
        assert_eq!(json["scopeId"], "s2");
        assert_eq!(json["callId"], "call-1");
    }
}
