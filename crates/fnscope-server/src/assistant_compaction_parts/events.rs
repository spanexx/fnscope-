//! Persists compaction events through the existing agent event pipeline.

use fnscope_agent::AgentEvent;
use fnscope_store::{AssistantSession, Store};

use crate::agent::stream;

/// Ensures the turn scope exists so persisted compaction events have a parent row.
pub fn ensure_scope(
    store: &Store,
    session: &AssistantSession,
    assistant_seq: i64,
    scope_id: &str,
    mode: &str,
) -> bool {
    match store.get_agent_scope(&session.id, scope_id) {
        Ok(Some(_)) => return true,
        Ok(None) => {}
        Err(_) => return false,
    }
    let mode = if matches!(mode.trim(), "plan" | "build" | "orchestrator") {
        mode.trim()
    } else {
        "build"
    };
    store
        .open_agent_scope(
            scope_id,
            &session.id,
            assistant_seq,
            None,
            mode,
            "Execution Scope",
        )
        .is_ok()
}

/// Persists then broadcasts one compaction event; failures never block an answer.
pub fn emit(
    store: &Store,
    session: &AssistantSession,
    assistant_seq: i64,
    scope_id: &str,
    mode: &str,
    event: &AgentEvent,
) {
    if !ensure_scope(store, session, assistant_seq, scope_id, mode) {
        return;
    }
    let call_id = event.call_id().map(str::to_owned);
    let payload = event.payload().to_string();
    if let Ok(stored) = store.append_agent_event(
        &session.id,
        scope_id,
        event.kind(),
        call_id.as_deref(),
        &payload,
    ) {
        stream::publish(&session.id, &stored);
    }
}
