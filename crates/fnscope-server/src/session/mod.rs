//! Server-owned session runtime: identity, durable pending inbox, admission/pump
//! and snapshot hydration. HTTP handlers and engine adapters sit outside this seam.

mod routes;
mod runtime;
mod snapshot;

pub(crate) use routes::{
    cancel_scoped_assistant, cancel_scoped_turn, scoped_assistant_inbox,
    scoped_assistant_inbox_cancel, scoped_assistant_inbox_list, scoped_assistant_inbox_queue,
    scoped_assistant_inbox_steer, scoped_assistant_status,
};
pub(crate) use runtime::{resume_pending_inboxes, SessionRuntime};
pub(crate) use snapshot::{pending_views, session_response};

use crate::{AppState, ScopeConfig};

/// Session key for one scope: canonical project root, or the registry id.
pub(crate) fn session_scope_key(scope: &ScopeConfig) -> String {
    scope
        .project_root
        .clone()
        .unwrap_or_else(|| scope.id.clone())
}

/// Finds the registry scope whose session key (or registry id) matches.
pub(crate) fn find_session_scope(state: &AppState, requested: &str) -> Option<ScopeConfig> {
    state
        .registry
        .scopes()
        .into_iter()
        .find(|scope| session_scope_key(scope) == requested || scope.id == requested)
}
