//! Persists every controller event before broadcasting it.
//!
//! Persistence is the source of truth: a frame is published only after the row
//! is committed, so a reconnect or a second client never sees a gap.

use super::*;
#[cfg(test)]
use crate::agent::runtime::with_transient_retry;
use crate::agent::runtime::{persist_event, publish_transient_event};
#[cfg(test)]
use crate::agent::stream;

/// Event sink that writes one scope's events to SQLite, then broadcasts them.
pub(super) struct StoreSink {
    /// Shared store that owns the scope rows.
    pub(super) store: Arc<Store>,
    /// Owning assistant session for session-scoped scope/event keys.
    pub(super) session_id: String,
    /// Scope whose events this sink appends.
    pub(super) scope_id: String,
    /// First persistence error, surfaced after the controller run.
    pub(super) error: Option<String>,
    /// True once a mutation invalidated the workspace graph.
    pub(super) wrote: bool,
}

impl EventSink for StoreSink {
    /// Streams word-by-word thinking to live subscribers without a SQLite row;
    /// only the completed thought is persisted when the step finishes.
    fn emit_live(&mut self, event: AgentEvent) {
        if !publish_transient_event(&self.session_id, &self.scope_id, &event) {
            self.emit(event);
        }
    }

    fn emit(&mut self, event: AgentEvent) {
        if matches!(event, AgentEvent::WorkspaceInvalidated { .. }) {
            self.wrote = true;
        }
        if let Err(error) = persist_event(&self.store, &self.session_id, &self.scope_id, &event) {
            // Record the first failure but keep trying later events: one busy
            // write must not hide the rest of the turn from the transcript.
            if self.error.is_none() {
                self.error = Some(error.to_string());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transient_lock_errors_are_retried_until_the_write_succeeds() {
        let mut attempts = 0usize;
        let result = with_transient_retry(|| {
            attempts += 1;
            if attempts < 3 {
                anyhow::bail!("database is locked")
            }
            Ok("stored")
        });
        assert_eq!(result.expect("retry succeeds"), "stored");
        assert_eq!(attempts, 3);
    }

    #[test]
    fn thought_deltas_are_broadcast_live_but_only_completion_is_persisted() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("fnscope-sink-{stamp}"));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let store = Arc::new(Store::open(dir.join("fnscope.db")).expect("store"));
        let session = store
            .get_or_create_assistant_session("/projects/sink-test")
            .expect("session");
        let scope_id = format!("sink-{stamp}");
        store
            .open_agent_scope(&scope_id, &session.id, 1, None, "build", "Execution Scope")
            .expect("scope");
        let mut sink = StoreSink {
            store: Arc::clone(&store),
            session_id: session.id.clone(),
            scope_id: scope_id.clone(),
            error: None,
            wrote: false,
        };
        let mut receiver = stream::subscribe();
        sink.emit_live(AgentEvent::ThoughtDelta {
            step: 1,
            text: "word ".to_owned(),
        });
        let mut seen_live = false;
        for _ in 0..100 {
            match receiver.try_recv() {
                Ok(frame) if frame.scope_id == scope_id => {
                    assert_eq!(frame.kind, "ThoughtDelta");
                    assert_eq!(frame.seq, 0);
                    assert_eq!(frame.payload["text"], "word ");
                    seen_live = true;
                    break;
                }
                _ => std::thread::sleep(std::time::Duration::from_millis(5)),
            }
        }
        assert!(seen_live, "live substream should receive the delta");
        assert!(store
            .list_agent_events(&session.id, &scope_id, 0)
            .expect("events")
            .is_empty());
        sink.emit(AgentEvent::ThoughtCompleted {
            step: 1,
            duration_ms: 12,
            summary: "word".to_owned(),
            full_text: Some("word word".to_owned()),
        });
        let events = store
            .list_agent_events(&session.id, &scope_id, 0)
            .expect("events");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, "ThoughtCompleted");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn non_transient_errors_are_not_retried() {
        let mut attempts = 0usize;
        let result: anyhow::Result<&str> = with_transient_retry(|| {
            attempts += 1;
            anyhow::bail!("disk quota exceeded")
        });
        assert!(result.is_err());
        assert_eq!(attempts, 1);
    }
}
