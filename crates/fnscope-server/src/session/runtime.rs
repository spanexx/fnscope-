//! Single-flight per-session pending-input pump.
//!
//! Pending human inputs live in SQLite until promoted. One pump per session key
//! selects steers before queue rows, cooperatively stops an active human turn
//! only for a steer, preempts watcher turns, then starts the promoted request
//! through the normal turn path with a preacquired human lease.

use std::collections::HashSet;
use std::sync::Mutex;
use std::time::Duration;

use fnscope_store::Store;

use super::{find_session_scope, session_scope_key};
use crate::agent::stream;
use crate::AppState;

/// In-process owner of each session's pump busy period.
#[derive(Default)]
pub(crate) struct SessionRuntime {
    pumps: Mutex<HashSet<String>>,
}

impl SessionRuntime {
    /// Creates an idle runtime; durable inbox rows are recovered by `resume_pending_inboxes`.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    fn claim(&self, key: &str) -> bool {
        self.pumps
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(key.to_owned())
    }

    fn release(&self, key: &str) {
        self.pumps
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(key);
    }
}

/// Wakes a pump for every persisted inbox row (server start / route build).
pub(crate) fn resume_pending_inboxes(state: &std::sync::Arc<AppState>) {
    let Some(store) = state.registry.store() else {
        return;
    };
    let sessions = match store.pending_session_inbox_sessions() {
        Ok(sessions) => sessions,
        Err(error) => {
            eprintln!("session inbox resume failed: {error}");
            return;
        }
    };
    for session in sessions {
        if session.owner_key != "main" {
            continue;
        }
        let Some(scope) = find_session_scope(state, &session.scope_id) else {
            continue;
        };
        spawn_pump(state, &scope.id);
    }
}

/// Starts the session pump when none is active; safe to call on every wake.
pub(crate) fn spawn_pump(state: &std::sync::Arc<AppState>, scope_id: &str) {
    let Some(scope) = state.registry.scope(scope_id) else {
        return;
    };
    let key = session_scope_key(&scope);
    if !state.sessions.claim(&key) {
        return;
    }
    let state_for_task = std::sync::Arc::clone(state);
    let scope_for_task = scope_id.to_owned();
    tokio::spawn(async move {
        if let Err(error) = pump_loop(&state_for_task, &scope_for_task).await {
            eprintln!("session inbox pump failed for {scope_for_task}: {error}");
        }
        state_for_task.sessions.release(&key);
        if scope_has_pending(&state_for_task, &scope_for_task) {
            spawn_pump(&state_for_task, &scope_for_task);
        }
    });
}

fn scope_has_pending(state: &AppState, scope_id: &str) -> bool {
    let Some(scope) = state.registry.scope(scope_id) else {
        return false;
    };
    let Some(store) = state.registry.store() else {
        return false;
    };
    let key = session_scope_key(&scope);
    let Ok(Some(session)) = store.get_assistant_session(&key) else {
        return false;
    };
    store
        .list_session_inbox(&session.id)
        .map(|items| !items.is_empty())
        .unwrap_or(false)
}

fn remaining_pending(store: &Store, session_id: &str) -> usize {
    store
        .list_session_inbox(session_id)
        .map(|items| items.len())
        .unwrap_or(0)
}

async fn pump_loop(state: &std::sync::Arc<AppState>, scope_id: &str) -> anyhow::Result<()> {
    let mut handled_active: Option<String> = None;
    loop {
        let Some(scope) = state.registry.scope(scope_id) else {
            return Ok(());
        };
        let Some(store) = state.registry.store() else {
            return Ok(());
        };
        let key = session_scope_key(&scope);
        let session = store.get_or_create_assistant_session(&key)?;
        let pending = store.list_session_inbox(&session.id)?;
        if pending.is_empty() {
            return Ok(());
        }
        let has_steer = pending.iter().any(|item| item.delivery == "steer");
        let status = state.turns.status(&key, "main");
        if let Some(active) = status.active_turn.as_ref() {
            if handled_active.as_deref() != Some(active.id.as_str()) {
                if active.owner_kind == "watcher" {
                    let displaced = state.turns.preempt_watchers(&key, "main");
                    for watcher_id in displaced {
                        state.watcher_presence.record_stop(
                            &scope.id,
                            &watcher_id,
                            "human",
                            "Stopped: the human sent a turn.",
                        );
                    }
                    handled_active = Some(active.id.clone());
                } else if has_steer && active.owner_kind == "human" {
                    state.turns.cancel_turn(&active.id);
                    handled_active = Some(active.id.clone());
                }
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
            continue;
        }
        handled_active = None;
        let lease = match state.turns.start_human(&key, "main", None).await {
            Ok(lease) => lease,
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(25)).await;
                continue;
            }
        };
        let Some(item) = store.promote_session_inbox(&session.id)? else {
            lease.finish("cancelled", Some("pending input cancelled before delivery"));
            drop(lease);
            continue;
        };
        stream::publish_inbox_changed(&session.id, remaining_pending(&store, &session.id));
        let request =
            match serde_json::from_str::<crate::assistant::AssistantRequest>(&item.request_json) {
                Ok(request) => request,
                Err(error) => {
                    eprintln!(
                        "session inbox item {} had invalid request: {error}",
                        item.id
                    );
                    lease.finish("failed", Some("invalid pending request payload"));
                    drop(lease);
                    continue;
                }
            };
        let _ = crate::answer_in_scope_with_turn(state, scope_id, request, Some(lease), None).await;
        stream::publish_inbox_changed(&session.id, remaining_pending(&store, &session.id));
    }
}
