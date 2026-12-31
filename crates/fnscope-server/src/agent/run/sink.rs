//! Persists every controller event before broadcasting it.
//!
//! Persistence is the source of truth: a frame is published only after the row
//! is committed, so a reconnect or a second client never sees a gap.

use super::*;

/// Short backoff schedule for transient SQLite lock/busy errors.
const STORE_RETRY_DELAYS_MS: [u64; 4] = [10, 25, 50, 100];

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

/// True for transient status events that are broadcast live but never stored.
fn is_live_only(event: &AgentEvent) -> bool {
    matches!(
        event,
        AgentEvent::ThoughtDelta { .. }
            | AgentEvent::ProviderRetrying { .. }
            | AgentEvent::ProviderRetryResolved { .. }
    )
}

impl EventSink for StoreSink {
    /// Streams thinking and retry status to live subscribers without a SQLite
    /// row; only durable scope events are persisted.
    fn emit_live(&mut self, event: AgentEvent) {
        if is_live_only(&event) {
            stream::publish_transient(&self.session_id, &self.scope_id, &event);
            return;
        }
        self.emit(event);
    }

    fn emit(&mut self, event: AgentEvent) {
        // Retry status is transient even if a caller reaches `emit` directly;
        // it must never create a durable event row.
        if matches!(
            event,
            AgentEvent::ProviderRetrying { .. } | AgentEvent::ProviderRetryResolved { .. }
        ) {
            stream::publish_transient(&self.session_id, &self.scope_id, &event);
            return;
        }
        if matches!(event, AgentEvent::WorkspaceInvalidated { .. }) {
            self.wrote = true;
        }
        let kind = event.kind();
        let call_id = event.call_id().map(str::to_owned);
        let payload = event.payload().to_string();
        let store = Arc::clone(&self.store);
        let session_id = self.session_id.clone();
        let scope_id = self.scope_id.clone();
        let result = with_transient_retry(|| {
            store.append_agent_event(&session_id, &scope_id, kind, call_id.as_deref(), &payload)
        });
        match result {
            Ok(stored) => stream::publish(&self.session_id, &stored),
            Err(error) => {
                // Record the first failure but keep trying later events: one busy
                // write must not hide the rest of the turn from the transcript.
                if self.error.is_none() {
                    self.error = Some(error.to_string());
                }
            }
        }
    }
}

/// True for SQLite's transient lock/busy family, which a short retry can clear.
fn is_transient_store_error(error: &anyhow::Error) -> bool {
    let text = format!("{error:#}").to_lowercase();
    text.contains("database is locked")
        || text.contains("database table is locked")
        || text.contains("sqlite_busy")
        || text.contains("database is busy")
        || text.contains("locked")
}

/// Retries transient lock errors with a tiny bounded backoff.
fn with_transient_retry<T>(mut operation: impl FnMut() -> anyhow::Result<T>) -> anyhow::Result<T> {
    let mut attempt = 0usize;
    loop {
        match operation() {
            Ok(value) => return Ok(value),
            Err(error) => {
                if attempt < STORE_RETRY_DELAYS_MS.len() && is_transient_store_error(&error) {
                    std::thread::sleep(std::time::Duration::from_millis(
                        STORE_RETRY_DELAYS_MS[attempt],
                    ));
                    attempt += 1;
                    continue;
                }
                return Err(error);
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
    fn provider_retry_events_are_broadcast_live_but_not_persisted() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("fnscope-sink-retry-{stamp}"));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let store = Arc::new(Store::open(dir.join("fnscope.db")).expect("store"));
        let session = store
            .get_or_create_assistant_session("/projects/sink-retry")
            .expect("session");
        let scope_id = format!("sink-retry-{stamp}");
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
        let receive = |receiver: &mut tokio::sync::broadcast::Receiver<stream::StreamEvent>,
                       kind: &str|
         -> stream::StreamEvent {
            for _ in 0..100 {
                if let Ok(frame) = receiver.try_recv() {
                    if frame.scope_id == scope_id && frame.kind == kind {
                        return frame;
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            panic!("live substream should receive {kind}");
        };

        sink.emit_live(AgentEvent::ProviderRetrying {
            attempt: 2,
            max_attempts: 8,
            delay_ms: 4_000,
            reason: "HTTP 503".to_owned(),
        });
        let retrying = receive(&mut receiver, "ProviderRetrying");
        assert_eq!(retrying.seq, 0);
        assert_eq!(retrying.payload["attempt"], 2);
        assert_eq!(retrying.payload["maxAttempts"], 8);
        assert_eq!(retrying.payload["delayMs"], 4_000);
        assert_eq!(retrying.payload["reason"], "HTTP 503");

        sink.emit_live(AgentEvent::ProviderRetryResolved { retries: 2 });
        let resolved = receive(&mut receiver, "ProviderRetryResolved");
        assert_eq!(resolved.seq, 0);
        assert_eq!(resolved.payload["retries"], 2);

        // Even a direct `emit` must stay transient for retry status events.
        sink.emit(AgentEvent::ProviderRetryResolved { retries: 3 });
        let resolved = receive(&mut receiver, "ProviderRetryResolved");
        assert_eq!(resolved.seq, 0);
        assert_eq!(resolved.payload["retries"], 3);

        assert!(store
            .list_agent_events(&session.id, &scope_id, 0)
            .expect("events")
            .is_empty());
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
