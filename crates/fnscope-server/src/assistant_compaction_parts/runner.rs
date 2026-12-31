//! Compaction runner: summarize older turns, persist the row and emit events.

use fnscope_agent::AgentEvent;
use fnscope_store::{AssistantCompaction, AssistantMessage, AssistantSession, Store};

use crate::assistant::AssistantBackend;
use crate::assistant_memory::{estimate_tokens, Checkpoint};

use super::events;
use super::summary::{
    build_summary_prompt, clip_chars, deterministic_summary, plan_cutoff, MAX_SUMMARY_CHARS,
};

/// Inputs for one auto, manual or overflow compaction.
pub struct CompactionRunRequest<'a> {
    /// Store owning the session archive and events.
    pub store: &'a Store,
    /// Session backend used to write the summary; `None` uses the fallback.
    pub backend: Option<&'a dyn AssistantBackend>,
    /// Session owning the conversation.
    pub session: &'a AssistantSession,
    /// Archived messages including the current user turn.
    pub messages: &'a [AssistantMessage],
    /// Current user turn seq, always kept beside the checkpoint.
    pub current_user_seq: i64,
    /// Assistant placeholder seq, also the `s<N>` scope number.
    pub assistant_seq: i64,
    /// Turn execution scope id (`s<assistant_seq>`).
    pub scope_id: &'a str,
    /// Turn mode (`plan` or `build`) for scope creation.
    pub mode: &'a str,
    /// `auto`, `manual` or `overflow`.
    pub reason: &'a str,
    /// Verbatim suffix token budget.
    pub keep_tokens: i64,
    /// Effective auto threshold reported on the started event.
    pub ceiling: i64,
    /// Estimated prompt overhead excluding older messages and previous summary.
    pub base_tokens: usize,
    /// Session model id reported on events and stored on the row.
    pub model: Option<&'a str>,
}

/// Result of one compaction attempt.
#[derive(Clone, Debug)]
pub struct CompactionRunOutcome {
    /// True when a completed checkpoint is available.
    pub completed: bool,
    /// Highest seq covered by the checkpoint.
    pub through_seq: i64,
    /// Checkpoint summary when completed.
    pub summary: Option<String>,
    /// Estimated prompt tokens before compaction.
    pub tokens_before: i64,
    /// Estimated prompt tokens after compaction.
    pub tokens_after: i64,
    /// Failure text when not completed.
    pub error: Option<String>,
    /// Checkpoint handed to prompt assembly.
    pub checkpoint: Option<Checkpoint>,
}

impl CompactionRunOutcome {
    /// Concise assistant reply used by manual `/compact` turns.
    pub fn response_text(&self) -> String {
        if self.completed {
            format!(
                "Compacted conversation through #m{}: ~{} → ~{} tokens.",
                self.through_seq, self.tokens_before, self.tokens_after
            )
        } else {
            format!(
                "Compaction failed: {}",
                self.error.as_deref().unwrap_or("nothing to compact yet")
            )
        }
    }
}

/// Runs one compaction, falling back to a deterministic summary on model failure.
pub fn run_compaction(request: CompactionRunRequest<'_>) -> CompactionRunOutcome {
    let previous = request
        .store
        .latest_completed_assistant_compaction(&request.session.id)
        .ok()
        .flatten()
        .filter(|row| row.through_seq > request.session.focus_seq);
    let previous_tokens = previous
        .as_ref()
        .map(|row| estimate_tokens(&row.summary) + 8)
        .unwrap_or(0);
    let model = request
        .model
        .map(str::trim)
        .filter(|model| !model.is_empty())
        .map(str::to_owned);
    let plan = plan_cutoff(
        request.messages,
        request.session.focus_seq,
        request.current_user_seq,
        request.keep_tokens,
        previous.as_ref(),
    );
    let Some(plan) = plan else {
        let tokens_before = (request.base_tokens + previous_tokens) as i64;
        let through_seq = previous
            .as_ref()
            .map(|row| row.through_seq)
            .unwrap_or(request.session.focus_seq);
        events::emit(
            request.store,
            request.session,
            request.assistant_seq,
            request.scope_id,
            request.mode,
            &AgentEvent::CompactionStarted {
                reason: request.reason.to_owned(),
                model: model.clone(),
                tokens_before,
                ceiling: request.ceiling,
            },
        );
        let row = AssistantCompaction {
            assistant_session_id: request.session.id.clone(),
            project_scope_id: request.session.scope_id.clone(),
            owner_key: request.session.owner_key.clone(),
            through_seq,
            reason: request.reason.to_owned(),
            status: "running".to_owned(),
            tokens_before,
            tokens_after: tokens_before,
            keep_tokens: request.keep_tokens,
            model: model.clone(),
            ..AssistantCompaction::default()
        };
        if let Ok(stored) = request.store.insert_assistant_compaction(&row) {
            let _ = request
                .store
                .fail_assistant_compaction(&stored.id, "Nothing to compact yet");
        }
        events::emit(
            request.store,
            request.session,
            request.assistant_seq,
            request.scope_id,
            request.mode,
            &AgentEvent::CompactionFailed {
                reason: request.reason.to_owned(),
                error: "Nothing to compact yet".to_owned(),
            },
        );
        return CompactionRunOutcome {
            completed: false,
            through_seq,
            summary: None,
            tokens_before,
            tokens_after: tokens_before,
            error: Some("Nothing to compact yet".to_owned()),
            checkpoint: None,
        };
    };

    let tokens_before =
        (request.base_tokens + previous_tokens + plan.tokens_compacted + plan.tokens_kept) as i64;
    events::emit(
        request.store,
        request.session,
        request.assistant_seq,
        request.scope_id,
        request.mode,
        &AgentEvent::CompactionStarted {
            reason: request.reason.to_owned(),
            model: model.clone(),
            tokens_before,
            ceiling: request.ceiling,
        },
    );
    let row = AssistantCompaction {
        assistant_session_id: request.session.id.clone(),
        project_scope_id: request.session.scope_id.clone(),
        owner_key: request.session.owner_key.clone(),
        through_seq: plan.through_seq,
        reason: request.reason.to_owned(),
        status: "running".to_owned(),
        tokens_before,
        keep_tokens: request.keep_tokens,
        model: model.clone(),
        ..AssistantCompaction::default()
    };
    let stored = match request.store.insert_assistant_compaction(&row) {
        Ok(stored) => stored,
        Err(error) => {
            let message = format!("could not store compaction row: {error}");
            events::emit(
                request.store,
                request.session,
                request.assistant_seq,
                request.scope_id,
                request.mode,
                &AgentEvent::CompactionFailed {
                    reason: request.reason.to_owned(),
                    error: message.clone(),
                },
            );
            return CompactionRunOutcome {
                completed: false,
                through_seq: plan.through_seq,
                summary: None,
                tokens_before,
                tokens_after: tokens_before,
                error: Some(message),
                checkpoint: None,
            };
        }
    };

    let previous_summary = previous
        .as_ref()
        .map(|row| row.summary.as_str())
        .filter(|summary| !summary.trim().is_empty());
    let summary = match (previous_summary, plan.compacted.is_empty()) {
        (Some(previous), true) => clip_chars(previous.trim(), MAX_SUMMARY_CHARS),
        (previous, false) => summarize(request.backend, previous, &plan.compacted)
            .unwrap_or_else(|| deterministic_summary(previous, &plan.compacted, plan.through_seq)),
        (None, true) => deterministic_summary(None, &plan.compacted, plan.through_seq),
    };
    let summary = clip_chars(summary.trim(), MAX_SUMMARY_CHARS);
    let tokens_after =
        (request.base_tokens + estimate_tokens(&summary) + 8 + plan.tokens_kept) as i64;
    if let Err(error) =
        request
            .store
            .complete_assistant_compaction(&stored.id, &summary, tokens_after)
    {
        let message = format!("could not complete compaction row: {error}");
        events::emit(
            request.store,
            request.session,
            request.assistant_seq,
            request.scope_id,
            request.mode,
            &AgentEvent::CompactionFailed {
                reason: request.reason.to_owned(),
                error: message.clone(),
            },
        );
        return CompactionRunOutcome {
            completed: false,
            through_seq: plan.through_seq,
            summary: None,
            tokens_before,
            tokens_after,
            error: Some(message),
            checkpoint: None,
        };
    }
    events::emit(
        request.store,
        request.session,
        request.assistant_seq,
        request.scope_id,
        request.mode,
        &AgentEvent::CompactionCompleted {
            reason: request.reason.to_owned(),
            summary: summary.clone(),
            through_seq: plan.through_seq,
            tokens_before,
            tokens_after,
            model: model.clone(),
        },
    );
    CompactionRunOutcome {
        completed: true,
        through_seq: plan.through_seq,
        summary: Some(summary.clone()),
        tokens_before,
        tokens_after,
        error: None,
        checkpoint: Some(Checkpoint {
            through_seq: plan.through_seq,
            summary,
        }),
    }
}

/// Calls the backend once, retrying once when the model returns an empty reply.
fn summarize(
    backend: Option<&dyn AssistantBackend>,
    previous_summary: Option<&str>,
    compacted: &[&AssistantMessage],
) -> Option<String> {
    let backend = backend?;
    let (system, prompt) = build_summary_prompt(previous_summary, compacted);
    for _ in 0..2 {
        match backend.answer(&system, &[], &prompt, None) {
            Ok(text) if !text.trim().is_empty() => return Some(text.trim().to_owned()),
            Ok(_) => continue,
            Err(_) => return None,
        }
    }
    None
}
