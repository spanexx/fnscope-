//! Background worker loop for one durable sub-agent session.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use fnscope_agent::CancelToken;
use fnscope_store::{Store, SubagentMessageRecord};

use super::{active_workers, workers, SubagentRuntime};
use crate::assistant::AssistantMessage;

static SCOPE_COUNTER: AtomicU64 = AtomicU64::new(1);

fn next_scope_id(parent_seq: i64) -> String {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
        % 1_000_000;
    let counter = SCOPE_COUNTER.fetch_add(1, Ordering::Relaxed) % 1000;
    format!("s{}.{}", parent_seq, millis * 1000 + counter)
}

/// Parks active sub-agent rows across every stored project at server start.
pub fn suspend_all(state: &crate::AppState) {
    let Some(store) = state.registry.store() else {
        return;
    };
    let _ = store.suspend_dangling_subagent_sessions();
    let _ = store.release_all_worker_leases();
}

/// Parks running sub-agent rows in one project scope (targeted recovery/tests).
pub fn suspend_dangling_sessions(store: &Store, project_scope_id: &str) -> usize {
    let Ok(rows) = store.list_agent_sessions(project_scope_id) else {
        return 0;
    };
    let mut changed = 0;
    for row in rows {
        if row.session_kind == "subagent" && row.status == "running" {
            if store
                .update_agent_session(
                    project_scope_id,
                    &row.id,
                    Some("suspended"),
                    None,
                    None,
                    None,
                )
                .is_ok()
            {
                changed += 1;
            }
        }
    }
    changed
}

/// Builds this worker's own prior-turn history from its durable message queue.
///
/// Prior parent prompts become user turns and prior worker replies become
/// assistant turns; the current prompt and still-queued messages are excluded so
/// a worker never borrows the parent conductor transcript.
pub(super) fn worker_history(
    messages: &[SubagentMessageRecord],
    current_id: &str,
) -> Vec<AssistantMessage> {
    messages
        .iter()
        .filter(|message| message.id != current_id && message.status == "delivered")
        .filter_map(|message| {
            let role = match message.sender.as_str() {
                "parent" => "user",
                "subagent" => "assistant",
                _ => return None,
            };
            let content = message.text.trim();
            if content.is_empty() {
                return None;
            }
            Some(AssistantMessage {
                role: role.to_owned(),
                content: content.to_owned(),
            })
        })
        .collect()
}

pub(super) fn is_active(session_id: &str) -> bool {
    active_workers()
        .lock()
        .ok()
        .is_some_and(|set| set.contains(session_id))
}

pub(super) fn cancel_session(session_id: &str) {
    if let Some(token) = workers()
        .lock()
        .ok()
        .and_then(|map| map.get(session_id).cloned())
    {
        token.cancel();
    }
}

pub(super) fn spawn_worker(
    store: Arc<Store>,
    project_scope_id: String,
    parent_session_id: String,
    child_session_id: String,
    runtime: Arc<SubagentRuntime>,
) {
    {
        let Ok(mut active) = active_workers().lock() else {
            return;
        };
        if !active.insert(child_session_id.clone()) {
            return;
        }
    }
    std::thread::spawn(move || {
        run_worker(
            store,
            project_scope_id,
            parent_session_id,
            child_session_id.clone(),
            runtime,
        );
        if let Ok(mut active) = active_workers().lock() {
            active.remove(&child_session_id);
        }
        if let Ok(mut map) = workers().lock() {
            map.remove(&child_session_id);
        }
    });
}

fn run_worker(
    store: Arc<Store>,
    project_scope_id: String,
    parent_session_id: String,
    child_session_id: String,
    runtime: Arc<SubagentRuntime>,
) {
    let token = CancelToken::new();
    if let Ok(mut map) = workers().lock() {
        map.insert(child_session_id.clone(), token.clone());
    }
    loop {
        if token.is_cancelled() || runtime.cancel.is_cancelled() {
            break;
        }
        let Some(session) = store
            .get_agent_session(&project_scope_id, &child_session_id)
            .ok()
            .flatten()
        else {
            break;
        };
        if session.status == "cancelled" || session.status == "paused" {
            break;
        }
        if store.worker_is_paused(&child_session_id).unwrap_or(false) {
            break;
        }
        let messages = store
            .list_subagent_messages(&child_session_id)
            .unwrap_or_default();
        let Some(next) = messages
            .iter()
            .find(|message| message.status == "queued")
            .cloned()
        else {
            if !store.worker_is_paused(&child_session_id).unwrap_or(false) {
                let _ = store.update_agent_session(
                    &project_scope_id,
                    &child_session_id,
                    Some("idle"),
                    None,
                    None,
                    None,
                );
                let _ = store.set_worker_assignment_status(&child_session_id, "idle");
            }
            break;
        };
        let history = worker_history(&messages, &next.id);
        let _ = store.deliver_subagent_message(&next.id);
        let scope_id = next_scope_id(runtime.parent_seq);
        let parent_scope = format!("s{}", runtime.parent_seq);
        let _ = store.update_agent_session(
            &project_scope_id,
            &child_session_id,
            Some("running"),
            None,
            None,
            Some(&scope_id),
        );
        let read_only = session.interaction_mode == "read_only";
        let mode = if read_only { "plan" } else { "build" };
        let _ = store.open_agent_scope(
            &scope_id,
            &parent_session_id,
            runtime.parent_seq,
            Some(&parent_scope),
            mode,
            &session.label,
        );
        let assignment = store
            .get_worker_assignment(&child_session_id)
            .ok()
            .flatten();
        let allowed_tools = assignment
            .as_ref()
            .map(|assignment| assignment.allowed_tools.clone())
            .unwrap_or_default();
        let role_context = assignment
            .as_ref()
            .map(|assignment| {
                super::spawn_config::worker_role_context(
                    &assignment.instructions,
                    &assignment.skills,
                )
            })
            .unwrap_or_default();
        let context = format!(
            "{}\n\nYou are durable sub-agent `{}`. Continue the parent task using only this \
             sub-agent session's transcript. Report concrete results back to the parent.{}",
            runtime.context, session.label, role_context
        );
        let backend = runtime
            .backend
            .worker_backend(session.model.as_deref(), session.thinking.as_deref())
            .unwrap_or_else(|| Arc::clone(&runtime.backend));
        let _ = store.begin_worker_turn(&child_session_id);
        let outcome = crate::agent::run::execute_scope_with_ui(
            &scope_id,
            runtime.parent_seq,
            mode,
            &runtime.access,
            &allowed_tools,
            read_only,
            &parent_session_id,
            &next.text,
            &runtime.root,
            &runtime.terminal,
            &store,
            backend,
            runtime.system.clone(),
            history,
            context,
            None,
            None,
            token.clone(),
            Vec::new(),
            Arc::clone(&runtime.ui),
            "mcp",
            None,
        );
        let (answer, status, seal_reason, ok, error_text) = match outcome {
            Ok((outcome, _, _)) => (outcome.answer, "idle", "final", true, None),
            Err(error) => {
                let text = error.to_string();
                (
                    format!("sub-agent turn failed: {text}"),
                    "failed",
                    "error",
                    false,
                    Some(text),
                )
            }
        };
        let _ = store.finish_worker_turn(&child_session_id, ok, error_text.as_deref(), status);
        let _ = store.seal_agent_scope(&parent_session_id, &scope_id, "sealed", seal_reason);
        if let Ok(reply) = store.enqueue_subagent_message(
            &project_scope_id,
            &parent_session_id,
            &child_session_id,
            next.turn_id.as_deref(),
            "subagent",
            &answer,
        ) {
            let _ = store.deliver_subagent_message(&reply.id);
        }
        let _ = store.update_agent_session(
            &project_scope_id,
            &child_session_id,
            Some(status),
            None,
            None,
            Some(&scope_id),
        );
        crate::agent::clock_hooks::record_worker_run(
            &store,
            &project_scope_id,
            &child_session_id,
            &session.label,
            status,
            next.turn_id.as_deref(),
        );
    }
    let _ = store.release_worker_lease(&child_session_id);
}
