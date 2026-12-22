//! Shared event emission and workspace sync for every agent harness.
//!
//! The built-in loop and the OpenCode mirror both turn controller-shaped events
//! into durable scope rows and live stream frames. This module owns that one
//! ordering rule - commit first, broadcast second - plus the workspace handle a
//! harness may hold, so neither harness re-implements them.

use crate::agent::stream;
use crate::agent::trace::Tracer;
use crate::agent::workspace_sync::WorkspaceSync;
use crate::rescan::RescanCoordinator;
use fnscope_agent::AgentEvent;
use fnscope_store::{AgentEvent as StoredEvent, GraphChangeSummary, Store};
use serde_json::json;
use std::sync::Arc;

/// Short backoff schedule for transient SQLite lock/busy errors.
const STORE_RETRY_DELAYS_MS: [u64; 4] = [10, 25, 50, 100];

/// Where a harness sends workspace invalidations after a mutation.
///
/// Built-in turns batch through [`WorkspaceSync`] so the controller flushes at
/// batch boundaries; the OpenCode mirror still owns its loop and rescans
/// immediately. Both go through [`sync_workspace`], so the policy is shared
/// while each harness keeps its own scan timing.
#[derive(Clone, Default)]
pub(crate) enum WorkspaceSyncHandle {
    /// Nothing to sync (store-less embeds and unit tests).
    #[default]
    Disabled,
    /// Deferred, single-flight gate shared with the controller and tools.
    Batched(Arc<WorkspaceSync>),
    /// Immediate coordinator pair for harnesses that own their turn loop.
    Immediate {
        /// Single-flight coordinator; `None` in tests that only count calls.
        rescan: Option<Arc<RescanCoordinator>>,
        /// Project scope id (`project-...`), never the `s<N>` execution scope.
        project_scope_id: String,
    },
}

impl WorkspaceSyncHandle {
    /// Wraps the turn's batched scan gate.
    pub(crate) fn batched(gate: Arc<WorkspaceSync>) -> Self {
        Self::Batched(gate)
    }

    /// Wraps a coordinator for a harness that syncs per tool.
    pub(crate) fn immediate(
        rescan: Option<Arc<RescanCoordinator>>,
        project_scope_id: impl Into<String>,
    ) -> Self {
        Self::Immediate {
            rescan,
            project_scope_id: project_scope_id.into(),
        }
    }
}

/// Runs one workspace sync through whichever handle is attached.
///
/// Returns the coordinator summary when a scan actually ran, and an empty
/// summary otherwise, so callers can fall back to the paths they already know.
pub(crate) fn sync_workspace(handle: &WorkspaceSyncHandle, source: &str) -> GraphChangeSummary {
    match handle {
        WorkspaceSyncHandle::Disabled => GraphChangeSummary::default(),
        WorkspaceSyncHandle::Batched(gate) => gate.flush(source).unwrap_or_default(),
        WorkspaceSyncHandle::Immediate {
            rescan,
            project_scope_id,
        } => rescan
            .as_ref()
            .and_then(|rescan| rescan.rescan(project_scope_id, source).ok())
            .unwrap_or_default(),
    }
}

/// Persists one event, then broadcasts it; the row is the source of truth.
///
/// Nothing may publish before this returns: a reconnecting subscriber would
/// otherwise see a frame with no durable row behind it.
pub(crate) fn persist_event(
    store: &Store,
    session_id: &str,
    scope_id: &str,
    event: &AgentEvent,
) -> anyhow::Result<StoredEvent> {
    let kind = event.kind();
    let call_id = event.call_id().map(str::to_owned);
    let payload = event.payload().to_string();
    let stored = with_transient_retry(|| {
        store.append_agent_event(session_id, scope_id, kind, call_id.as_deref(), &payload)
    })?;
    stream::publish(session_id, &stored);
    Ok(stored)
}

/// Broadcasts a live-only event without a durable row.
///
/// Returns true when the event was transient and must not be persisted; the
/// completed thought is written later, when the step finishes.
pub(crate) fn publish_transient_event(
    session_id: &str,
    scope_id: &str,
    event: &AgentEvent,
) -> bool {
    if matches!(event, AgentEvent::ThoughtDelta { .. }) {
        stream::publish_transient(session_id, scope_id, event);
        return true;
    }
    false
}

/// Persists then broadcasts one scope's controller-shaped events.
///
/// This is the shared core behind both `StoreSink` (built-in loop) and the
/// OpenCode mirror; the only difference is the optional tracer.
pub(crate) struct EventEmitter {
    /// Shared store that owns the scope rows.
    pub(crate) store: Arc<Store>,
    /// Owning assistant session for session-scoped scope/event keys.
    pub(crate) session_id: String,
    /// Scope whose events this emitter appends.
    pub(crate) scope_id: String,
    /// Optional diagnostic tracer for engine-side turns.
    pub(crate) tracer: Option<Arc<Tracer>>,
    /// First persistence error, surfaced after the harness run.
    pub(crate) error: Option<String>,
    /// True once a mutation invalidated the workspace graph.
    pub(crate) wrote: bool,
}

impl EventEmitter {
    /// Builds an emitter without a tracer, for tests and embedders.
    #[cfg(test)]
    pub(crate) fn new(store: Arc<Store>, session_id: String, scope_id: String) -> Self {
        Self::with_tracer(store, session_id, scope_id, None)
    }

    /// Builds an emitter that mirrors each persisted event into the tracer.
    pub(crate) fn with_tracer(
        store: Arc<Store>,
        session_id: String,
        scope_id: String,
        tracer: Option<Arc<Tracer>>,
    ) -> Self {
        Self {
            store,
            session_id,
            scope_id,
            tracer,
            error: None,
            wrote: false,
        }
    }

    /// Records one diagnostic stage when a tracer is attached.
    pub(crate) fn trace(
        &self,
        stage: &str,
        message: impl Into<String>,
        data: Option<serde_json::Value>,
    ) {
        if let Some(tracer) = self.tracer.as_deref() {
            tracer.record(stage, message, data);
        }
    }

    /// Persists one event before broadcasting it to the live stream.
    pub(crate) fn emit(&mut self, event: AgentEvent) {
        if matches!(event, AgentEvent::WorkspaceInvalidated { .. }) {
            self.wrote = true;
        }
        match persist_event(&self.store, &self.session_id, &self.scope_id, &event) {
            Ok(stored) => self.trace(
                "event",
                format!("{} seq={}", stored.kind, stored.seq),
                Some(json!({
                    "kind": stored.kind,
                    "seq": stored.seq,
                    "callId": stored.call_id,
                })),
            ),
            Err(error) => {
                self.trace(
                    "event.persist_failed",
                    format!("{}: {error}", event.kind()),
                    Some(json!({ "kind": event.kind(), "callId": event.call_id() })),
                );
                if self.error.is_none() {
                    self.error = Some(error.to_string());
                }
            }
        }
    }
}

impl fnscope_agent::EventSink for EventEmitter {
    /// Streams word-by-word thinking to live subscribers without a SQLite row;
    /// only the completed thought is persisted when the step finishes.
    fn emit_live(&mut self, event: AgentEvent) {
        if !publish_transient_event(&self.session_id, &self.scope_id, &event) {
            self.emit(event);
        }
    }

    fn emit(&mut self, event: AgentEvent) {
        EventEmitter::emit(self, event);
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
pub(crate) fn with_transient_retry<T>(
    mut operation: impl FnMut() -> anyhow::Result<T>,
) -> anyhow::Result<T> {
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
