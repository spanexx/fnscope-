//! Restart recovery checkpoints and bounded in-process sidecar retries.
//!
//! Suspended turns are never auto-resumed on startup: startup leaves them
//! suspended with their request checkpoint and the user chooses Resume or
//! Discard through the recovery routes.

use std::sync::Arc;

use fnscope_store::Store;

use crate::assistant::AssistantRequest;
use crate::{AppState, ResumeTarget};

/// Journal kind of the request checkpoint written once a turn owns its archive rows.
pub(crate) const REQUEST_CHECKPOINT_KIND: &str = "request";
/// Journal kind appended before each in-process sidecar retry attempt.
pub(crate) const RESUME_JOURNAL_KIND: &str = "resume";
/// Journal kind appended when the bounded sidecar retry budget is exhausted.
pub(crate) const RESUME_EXHAUSTED_KIND: &str = "resume_exhausted";
/// Maximum in-process sidecar retry attempts for one live turn.
pub(crate) const MAX_SIDECAR_RETRY_ATTEMPTS: usize = 3;
/// Base delay between in-process sidecar retries.
const RETRY_DELAY_MS: u64 = 200;

/// Writes the serialized request checkpoint on the durable turn lease.
pub(crate) fn checkpoint_request(
    lease: &crate::agent::turns::TurnLease,
    request: &AssistantRequest,
) {
    if let Ok(value) = serde_json::to_value(request) {
        let origin = request
            .origin
            .clone()
            .or_else(|| lease.origin().map(str::to_owned));
        lease.checkpoint(
            REQUEST_CHECKPOINT_KIND,
            &serde_json::json!({ "request": value, "origin": origin }),
        );
    }
}

/// Reads the saved request for explicit-recovery tests and future tooling.
#[cfg(test)]
fn saved_request(store: &Store, turn_id: &str) -> Option<AssistantRequest> {
    let entries = store.list_durability_journal(turn_id).ok()?;
    for entry in entries.into_iter().rev() {
        if entry.kind != REQUEST_CHECKPOINT_KIND {
            continue;
        }
        let value: serde_json::Value = serde_json::from_str(&entry.checkpoint_json).ok()?;
        let request = value.get("request")?;
        if let Ok(request) = serde_json::from_value::<AssistantRequest>(request.clone()) {
            if !request.question.trim().is_empty() {
                return Some(request);
            }
        }
    }
    None
}

fn resume_attempts(store: &Store, turn_id: &str) -> usize {
    store
        .list_durability_journal(turn_id)
        .map(|entries| {
            entries
                .into_iter()
                .filter(|entry| entry.kind == RESUME_JOURNAL_KIND)
                .count()
        })
        .unwrap_or(0)
}

fn seal_failed_archive(store: &Store, session_id: &str, assistant_seq: i64, message: &str) {
    let _ = store.update_assistant_message(
        session_id,
        assistant_seq,
        "interrupted",
        Some(message),
        None,
    );
    let scope_id = format!("s{assistant_seq}");
    let event = fnscope_agent::AgentEvent::ScopeSealed {
        reason: "error".to_owned(),
    };
    if let Ok(stored) = store.append_agent_event(
        session_id,
        &scope_id,
        event.kind(),
        None,
        &event.payload().to_string(),
    ) {
        crate::agent::stream::publish(session_id, &stored);
    }
    let _ = store.seal_agent_scope(session_id, &scope_id, "sealed", "error");
}

/// Schedules a bounded in-process retry or terminalizes a resumed turn on sidecar loss.
pub(crate) fn handle_sidecar_failure(
    state: &Arc<AppState>,
    scope_id: &str,
    request: &AssistantRequest,
    archived: &crate::assistant_helpers::ArchivedAsk,
    lease: &crate::agent::turns::TurnLease,
    error: &anyhow::Error,
) -> bool {
    if !crate::agent::sidecar_errors::is_retryable_sidecar_error(error) {
        return false;
    }
    let Some(store) = state.registry.store() else {
        return false;
    };
    let session_id = archived.session_id.as_str();
    let assistant_seq = archived.assistant_seq;
    let attempts = resume_attempts(&store, lease.id());
    if attempts >= MAX_SIDECAR_RETRY_ATTEMPTS {
        let message = format!(
            "Execution was interrupted repeatedly and will not be retried against the sidecar. \
             OpenCode sidecar failed: {error}"
        );
        let project = lease.info().project_scope_id.clone();
        let _ = store.append_durability_journal(
            &project,
            Some(session_id),
            lease.id(),
            RESUME_EXHAUSTED_KIND,
            "failed",
            &serde_json::json!({ "attempts": attempts, "error": message }),
        );
        seal_failed_archive(&store, session_id, assistant_seq, &message);
        lease.finish("failed", Some(&message));
        return true;
    }
    let attempt = attempts + 1;
    let reason = format!("OpenCode sidecar unavailable: {error}");
    let project = lease.info().project_scope_id.clone();
    let _ = store.append_durability_journal(
        &project,
        Some(session_id),
        lease.id(),
        RESUME_JOURNAL_KIND,
        "running",
        &serde_json::json!({ "attempt": attempt, "reason": reason }),
    );
    let turn_id = lease.id().to_owned();
    let origin = lease
        .origin()
        .map(str::to_owned)
        .or_else(|| request.origin.clone());
    let target = ResumeTarget {
        session_id: session_id.to_owned(),
        user_seq: archived.user_seq,
        assistant_seq,
        origin,
    };
    let request = request.clone();
    lease.finish("suspended", Some(&reason));
    let state_for_task = Arc::clone(state);
    let scope_id = scope_id.to_owned();
    let delay_ms = RETRY_DELAY_MS.saturating_mul(attempt as u64);
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
        let Some(store) = state_for_task.registry.store() else {
            return;
        };
        let mut turn = None;
        for _ in 0..40 {
            turn = store.get_turn(&turn_id).ok().flatten();
            match turn.as_ref().map(|row| row.status.as_str()) {
                Some("suspended") => break,
                Some("running") => {
                    tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                }
                _ => {
                    turn = None;
                    break;
                }
            }
        }
        let Some(turn) = turn.filter(|row| row.status == "suspended") else {
            return;
        };
        let Some(lease) = state_for_task.turns.resume_suspended(&turn) else {
            return;
        };
        let _ = crate::assistant_entry::answer_resume_via_task(
            &state_for_task,
            &scope_id,
            request,
            target,
            lease,
        )
        .await;
    });
    true
}

#[cfg(test)]
#[path = "recovery_tests.rs"]
mod tests;
