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
    /// Scope whose events this sink appends.
    pub(super) scope_id: String,
    /// First persistence error, surfaced after the controller run.
    pub(super) error: Option<String>,
    /// True once a mutation invalidated the workspace graph.
    pub(super) wrote: bool,
}

impl EventSink for StoreSink {
    fn emit(&mut self, event: AgentEvent) {
        if matches!(event, AgentEvent::WorkspaceInvalidated { .. }) {
            self.wrote = true;
        }
        let kind = event.kind();
        let call_id = event.call_id().map(str::to_owned);
        let payload = event.payload().to_string();
        let store = Arc::clone(&self.store);
        let scope_id = self.scope_id.clone();
        let result = with_transient_retry(|| {
            store.append_agent_event(&scope_id, kind, call_id.as_deref(), &payload)
        });
        match result {
            Ok(stored) => stream::publish(&stored),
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
