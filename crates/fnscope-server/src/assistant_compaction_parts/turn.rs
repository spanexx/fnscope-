//! Async turn integration: auto trigger, checkpoint loading and manual compact.

use std::sync::Arc;

use fnscope_store::{AssistantMessage, AssistantSession, Store};

use crate::assistant::AssistantBackend;
use crate::assistant_memory::{estimate_tokens, Checkpoint};

use super::policy::{auto_threshold, estimate_prompt_tokens, has_new_compactable_messages};
use super::runner::{run_compaction, CompactionRunOutcome, CompactionRunRequest};
use super::CompactionSettings;

/// Loads the newest completed checkpoint still valid for the session focus.
pub fn checkpoint_for_session(store: &Store, session: &AssistantSession) -> Option<Checkpoint> {
    store
        .latest_completed_assistant_compaction(&session.id)
        .ok()
        .flatten()
        .filter(|row| row.through_seq > session.focus_seq && !row.summary.trim().is_empty())
        .map(|row| Checkpoint {
            through_seq: row.through_seq,
            summary: row.summary,
        })
}

fn overhead_tokens(session: &AssistantSession, context: &str, question: &str) -> usize {
    estimate_tokens(crate::assistant::system_prompt())
        + estimate_tokens(&session.culture_notes)
        + estimate_tokens(context)
        + estimate_tokens(question)
}

fn threshold(settings: &CompactionSettings, session: &AssistantSession) -> usize {
    auto_threshold(
        settings
            .context_window
            .filter(|window| *window > 0)
            .map(|window| window as usize),
        session.token_ceiling.max(1) as usize,
        &settings.buffer,
    )
}

/// Runs auto compaction when due, then returns the checkpoint prompt assembly uses.
///
/// Model or store failures fall back to the previous checkpoint so normal answers
/// are never blocked by compaction.
pub async fn prepare_checkpoint(
    store: &Arc<Store>,
    backend: Option<&Arc<dyn AssistantBackend>>,
    archived: &crate::ArchivedAsk,
    settings: &CompactionSettings,
    scope_id: &str,
    context: &str,
    question: &str,
) -> Option<Checkpoint> {
    let store = Arc::clone(store);
    let backend = backend.cloned();
    let session = archived.session.clone();
    let messages = archived.messages.clone();
    let current_user_seq = archived.user_seq;
    let assistant_seq = archived.assistant_seq;
    let scope_id = scope_id.to_owned();
    let settings = settings.clone();
    let context = context.to_owned();
    let question = question.to_owned();
    tokio::task::spawn_blocking(move || {
        let previous = store
            .latest_completed_assistant_compaction(&session.id)
            .ok()
            .flatten()
            .filter(|row| row.through_seq > session.focus_seq);
        let previous_checkpoint = previous
            .as_ref()
            .filter(|row| !row.summary.trim().is_empty())
            .map(|row| Checkpoint {
                through_seq: row.through_seq,
                summary: row.summary.clone(),
            });
        if !settings.auto {
            return previous_checkpoint;
        }
        let ceiling = threshold(&settings, &session);
        let estimated = estimate_prompt_tokens(
            &session,
            &messages,
            current_user_seq,
            previous.as_ref(),
            &context,
            &question,
        );
        let previous_through = previous
            .as_ref()
            .map(|row| row.through_seq)
            .unwrap_or(session.focus_seq);
        if estimated < ceiling
            || !has_new_compactable_messages(
                &session,
                &messages,
                current_user_seq,
                previous_through,
            )
        {
            return previous_checkpoint;
        }
        let outcome = run_compaction(CompactionRunRequest {
            store: &store,
            backend: backend.as_deref(),
            session: &session,
            messages: &messages,
            current_user_seq,
            assistant_seq,
            scope_id: &scope_id,
            mode: &settings.mode,
            reason: "auto",
            keep_tokens: settings.keep_tokens,
            ceiling: ceiling as i64,
            base_tokens: overhead_tokens(&session, &context, &question),
            model: Some(settings.model.as_str()),
        });
        if outcome.completed {
            outcome.checkpoint.or(previous_checkpoint)
        } else {
            previous_checkpoint
        }
    })
    .await
    .unwrap_or(None)
}

/// Runs an explicit `/compact` command regardless of `autoCompaction`.
pub async fn run_manual_compaction(
    store: &Arc<Store>,
    backend: Option<&Arc<dyn AssistantBackend>>,
    archived: &crate::ArchivedAsk,
    settings: &CompactionSettings,
    scope_id: &str,
    context: &str,
    question: &str,
) -> CompactionRunOutcome {
    let store = Arc::clone(store);
    let backend = backend.cloned();
    let session = archived.session.clone();
    let messages: Vec<AssistantMessage> = archived.messages.clone();
    let current_user_seq = archived.user_seq;
    let assistant_seq = archived.assistant_seq;
    let scope_id = scope_id.to_owned();
    let settings = settings.clone();
    let context = context.to_owned();
    let question = question.to_owned();
    tokio::task::spawn_blocking(move || {
        let ceiling = threshold(&settings, &session);
        run_compaction(CompactionRunRequest {
            store: &store,
            backend: backend.as_deref(),
            session: &session,
            messages: &messages,
            current_user_seq,
            assistant_seq,
            scope_id: &scope_id,
            mode: &settings.mode,
            reason: "manual",
            keep_tokens: settings.keep_tokens,
            ceiling: ceiling as i64,
            base_tokens: overhead_tokens(&session, &context, &question),
            model: Some(settings.model.as_str()),
        })
    })
    .await
    .unwrap_or_else(|error| CompactionRunOutcome {
        completed: false,
        through_seq: 0,
        summary: None,
        tokens_before: 0,
        tokens_after: 0,
        error: Some(format!("compaction task failed: {error}")),
        checkpoint: None,
    })
}
