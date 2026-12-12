//! Persists every controller event before broadcasting it.
//!
//! Persistence is the source of truth: a frame is published only after the row
//! is committed, so a reconnect or a second client never sees a gap.

use super::*;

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
        if self.error.is_some() {
            return;
        }
        if matches!(event, AgentEvent::WorkspaceInvalidated { .. }) {
            self.wrote = true;
        }
        let kind = event.kind();
        let call_id = event.call_id().map(str::to_owned);
        let payload = event.payload().to_string();
        match self
            .store
            .append_agent_event(&self.scope_id, kind, call_id.as_deref(), &payload)
        {
            Ok(stored) => stream::publish(&stored),
            Err(error) => self.error = Some(error.to_string()),
        }
    }
}
