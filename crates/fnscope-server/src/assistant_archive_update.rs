//! Persists the final answer and optional culture summary after a model call.

use std::sync::Arc;

use axum::http::StatusCode;
use fnscope_store::Store;

use crate::assistant::AssistantBackend;
use crate::{assistant_memory, ArchivedAsk};

/// Error from archive finalization, with whether the archived turn should be echoed.
pub(crate) struct ArchiveFailure {
    /// HTTP status returned to the browser.
    pub(crate) status: StatusCode,
    /// Client-readable error text.
    pub(crate) message: String,
    /// True when the error happened after the turn was archived.
    pub(crate) archived: bool,
}

/// Updates the assistant placeholder, then folds the new turn into session memory.
///
/// LLM culture compaction stays detached and never delays the answer.
pub(crate) async fn finalize_answer_archive(
    store: &Arc<Store>,
    archived: &ArchivedAsk,
    memory_backend: &Arc<dyn AssistantBackend>,
    answer: Option<&str>,
    status: &str,
    succeeded: bool,
) -> Result<(), ArchiveFailure> {
    let session_id = archived.session_id.clone();
    let seq = archived.assistant_seq;
    let status_owned = status.to_owned();
    let content = answer.map(str::to_owned);
    let store_for_update = Arc::clone(store);
    let updated = tokio::task::spawn_blocking(move || {
        store_for_update.update_assistant_message(
            &session_id,
            seq,
            &status_owned,
            content.as_deref(),
            None,
        )
    })
    .await;
    if succeeded && !matches!(updated, Ok(Ok(()))) {
        return Err(ArchiveFailure {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: "the answer could not be written to the session archive".to_owned(),
            archived: false,
        });
    }
    if !succeeded {
        return Ok(());
    }
    let store_for_culture = Arc::clone(store);
    let session_for_culture = archived.session_id.clone();
    let previous_culture = archived.session.culture_notes.clone();
    let compaction_mode = archived.session.compaction_mode.clone();
    let culture_result = tokio::task::spawn_blocking(move || -> anyhow::Result<String> {
        let messages = store_for_culture
            .list_assistant_messages(&session_for_culture, crate::MAX_SESSION_MESSAGES)?;
        let culture = assistant_memory::update_culture(&previous_culture, &messages);
        store_for_culture.set_assistant_culture(&session_for_culture, &culture)?;
        Ok(culture)
    })
    .await;
    match culture_result {
        Ok(Ok(culture)) => {
            if compaction_mode == "llm"
                && assistant_memory::estimate_tokens(&culture) > assistant_memory::CULTURE_TOKEN_CAP
            {
                let store_for_summary = Arc::clone(store);
                let backend_for_summary = Arc::clone(memory_backend);
                let session_for_summary = archived.session_id.clone();
                tokio::task::spawn_blocking(move || {
                    let compacted = assistant_memory::compact_culture(
                        backend_for_summary.as_ref(),
                        "llm",
                        &culture,
                    );
                    let _ =
                        store_for_summary.set_assistant_culture(&session_for_summary, &compacted);
                });
            }
            Ok(())
        }
        Ok(Err(error)) => Err(ArchiveFailure {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: format!("could not update session memory: {error}"),
            archived: true,
        }),
        Err(error) => Err(ArchiveFailure {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: format!("session memory task failed: {error}"),
            archived: true,
        }),
    }
}
