//! Restart recovery checkpoints and bounded in-process sidecar retries.
//!
//! Suspended turns are never auto-resumed on startup: startup leaves them
//! suspended with their request checkpoint and the user chooses Resume or
//! Discard through the recovery routes.

use std::sync::Arc;

use fnscope_store::Store;
use serde::{Deserialize, Serialize};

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
/// Longest metadata text kept inside a recovery checkpoint.
const RECOVERY_METADATA_MAX_CHARS: usize = 240;
/// Longest reply excerpt kept inside a recovery checkpoint.
const RECOVERY_SNIPPET_MAX_CHARS: usize = 400;
/// Most direct-neighbour ids kept inside a recovery checkpoint.
const RECOVERY_INCLUDE_MAX: usize = 64;

/// Minimal request projection safe to persist for explicit crash recovery.
///
/// Prompt-only fields (`image`, hidden context, terminal digest, screen
/// snapshot, workbench context, quoted ranges, context refs, focus and full
/// history) are never represented here, so journal serialization cannot leak
/// them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RecoveryCheckpoint {
    /// User question needed to explain or resume the parked turn.
    pub question: String,
    /// Selected function id for the recovered turn.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub fn_id: String,
    /// Agent mode (`plan`/`build`) at checkpoint time.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub mode: String,
    /// Access level (`full`/`limited`) at checkpoint time.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub access: String,
    /// Whether the turn opted into the server-owned agent loop.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub agent_loop: bool,
    /// Explicit target session id, when the turn pinned one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_session_id: Option<String>,
    /// Author stamp (`watcher:<id>`), when the turn was not typed by the human.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    /// Archived message seq this turn replies to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_to_seq: Option<i64>,
    /// Bounded excerpt of the replied-to message, when it was carried.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_snippet: Option<String>,
    /// Optional slash command (for example `compact`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// Bounded direct callers/callees the user explicitly included.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub include: Vec<String>,
}

fn bounded_metadata(value: &str, max_chars: usize) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(max_chars).collect())
}

impl RecoveryCheckpoint {
    /// Projects a request down to the fields needed for explicit recovery.
    pub fn from_request(request: &AssistantRequest) -> Self {
        Self {
            question: request.question.clone(),
            fn_id: request
                .fn_id
                .chars()
                .take(RECOVERY_METADATA_MAX_CHARS)
                .collect(),
            mode: request
                .mode
                .chars()
                .take(RECOVERY_METADATA_MAX_CHARS)
                .collect(),
            access: request
                .access
                .chars()
                .take(RECOVERY_METADATA_MAX_CHARS)
                .collect(),
            agent_loop: request.agent_loop,
            target_session_id: request
                .target_session_id
                .as_deref()
                .and_then(|value| bounded_metadata(value, RECOVERY_METADATA_MAX_CHARS)),
            origin: request
                .origin
                .as_deref()
                .and_then(|value| bounded_metadata(value, RECOVERY_METADATA_MAX_CHARS)),
            reply_to_seq: request.reply_to_seq,
            reply_snippet: request
                .reply_snippet
                .as_deref()
                .and_then(|value| bounded_metadata(value, RECOVERY_SNIPPET_MAX_CHARS)),
            command: request
                .command
                .as_deref()
                .and_then(|value| bounded_metadata(value, RECOVERY_METADATA_MAX_CHARS)),
            include: request
                .include
                .iter()
                .take(RECOVERY_INCLUDE_MAX)
                .filter_map(|value| bounded_metadata(value, RECOVERY_METADATA_MAX_CHARS))
                .collect(),
        }
    }
}

/// Writes the redacted recovery checkpoint on the durable turn lease.
pub(crate) fn checkpoint_request(
    lease: &crate::agent::turns::TurnLease,
    request: &AssistantRequest,
) {
    let origin = request
        .origin
        .clone()
        .or_else(|| lease.origin().map(str::to_owned));
    let mut checkpoint = RecoveryCheckpoint::from_request(request);
    if checkpoint.origin.is_none() {
        checkpoint.origin = origin.clone();
    }
    lease.checkpoint(
        REQUEST_CHECKPOINT_KIND,
        &serde_json::json!({
            "schemaVersion": 1,
            "request": checkpoint,
            "origin": origin,
        }),
    );
}

/// Reads the saved recovery projection for explicit-recovery tests and tooling.
#[cfg(test)]
fn saved_checkpoint(store: &Store, turn_id: &str) -> Option<RecoveryCheckpoint> {
    let entries = store.list_durability_journal(turn_id).ok()?;
    for entry in entries.into_iter().rev() {
        if entry.kind != REQUEST_CHECKPOINT_KIND {
            continue;
        }
        let value: serde_json::Value = serde_json::from_str(&entry.checkpoint_json).ok()?;
        let request = value.get("request")?;
        if let Ok(checkpoint) = serde_json::from_value::<RecoveryCheckpoint>(request.clone()) {
            if !checkpoint.question.trim().is_empty() {
                return Some(checkpoint);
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
