//! Turn lease: owns one active turn's cancellation, binding and terminal outcome.

use std::sync::{Arc, Mutex};

use fnscope_agent::CancelToken;

use super::core::{TurnController, TurnInfo};

/// Held for a turn's lifetime; releasing activates the next queued turn.
pub struct TurnLease {
    pub(super) controller: Arc<TurnController>,
    pub(super) info: TurnInfo,
    pub(super) cancel: CancelToken,
    pub(super) bound_scope: Mutex<Option<(String, String)>>,
    pub(super) outcome: Mutex<Option<(String, Option<String>)>>,
}

impl TurnLease {
    /// Unique durable turn id (`trn_<hex>`).
    pub fn id(&self) -> &str {
        &self.info.id
    }

    /// Conversation metadata for this turn.
    pub fn info(&self) -> &TurnInfo {
        &self.info
    }

    /// Origin stamp carried from the request (`watcher:<id>` or `None`).
    pub fn origin(&self) -> Option<&str> {
        self.info.origin.as_deref()
    }

    /// Cooperative stop flag shared with the engine run registry.
    pub fn cancel_token(&self) -> CancelToken {
        self.cancel.clone()
    }

    /// Binds the turn to its archived messages and scope and tags live frames.
    pub fn bind(&self, assistant_session_id: &str, user_seq: i64, assistant_seq: i64) {
        let scope_id = format!("s{assistant_seq}");
        if let Some(store) = self.controller.store.as_ref() {
            let _ = store.bind_turn(
                &self.info.id,
                assistant_session_id,
                user_seq,
                assistant_seq,
                &scope_id,
            );
        }
        crate::agent::stream::bind_scope_turn(assistant_session_id, &scope_id, &self.info.id);
        if let Ok(mut bound) = self.bound_scope.lock() {
            *bound = Some((assistant_session_id.to_owned(), scope_id));
        }
    }

    /// Records the terminal status used when the lease releases.
    pub fn finish(&self, status: &str, error: Option<&str>) {
        if let Ok(mut outcome) = self.outcome.lock() {
            *outcome = Some((status.to_owned(), error.map(str::to_owned)));
        }
    }

    /// Appends a durable checkpoint so a restart can explain where work stopped.
    pub fn checkpoint(&self, kind: &str, payload: &serde_json::Value) {
        let Some(store) = self.controller.store.as_ref() else {
            return;
        };
        let session = self
            .bound_scope
            .lock()
            .ok()
            .and_then(|bound| bound.as_ref().map(|(session, _)| session.clone()));
        let _ = store.append_durability_journal(
            &self.info.project_scope_id,
            session.as_deref(),
            &self.info.id,
            kind,
            &self.info.status,
            payload,
        );
    }
}
