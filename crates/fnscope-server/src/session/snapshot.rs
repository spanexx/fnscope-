//! Session snapshot hydration: archived messages plus durable pending inputs.

use axum::response::IntoResponse;
use fnscope_store::SessionInboxItem;

use super::session_scope_key;
use crate::assistant::{AssistantSessionResponse, SessionPendingView};
use crate::{AppState, ScopeConfig, StatusCode};

/// Maps durable inbox rows into the browser snapshot shape.
pub(crate) fn pending_views(items: &[SessionInboxItem]) -> Vec<SessionPendingView> {
    items
        .iter()
        .map(|item| SessionPendingView {
            id: item.id.clone(),
            seq: item.seq,
            delivery: item.delivery.clone(),
            text: item.text.clone(),
            created_at: item.created_at.clone(),
        })
        .collect()
}

/// Reads one session and its archive + pending inbox, optionally advancing focus first.
pub(crate) async fn session_response(
    state: &AppState,
    scope: &ScopeConfig,
    reset: bool,
) -> axum::response::Response {
    let Some(store) = state.registry.store() else {
        return crate::unknown_scope(&scope.id);
    };
    let (token_ceiling, compaction_mode, settings) = {
        let ai = state
            .ai
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        (
            ai.settings.token_ceiling,
            ai.settings.compaction_mode.clone(),
            ai.settings.clone(),
        )
    };
    let context_window = crate::assistant_compaction::context_window_for_state(state, &settings);
    let key = session_scope_key(scope);
    let loaded =
        tokio::task::spawn_blocking(move || -> anyhow::Result<AssistantSessionResponse> {
            let session = store.get_or_create_assistant_session_with_defaults(
                &key,
                token_ceiling,
                &compaction_mode,
            )?;
            let session = if reset {
                let session = store.reset_assistant_focus(&session.id)?;
                crate::agent::code_repl::evict_session(&session.id);
                session
            } else {
                session
            };
            let messages =
                store.list_assistant_messages(&session.id, crate::MAX_SESSION_MESSAGES)?;
            let pending = pending_views(&store.list_session_inbox(&session.id)?);
            let mut view: crate::assistant::AssistantSessionView = (&session).into();
            view.context_window = context_window;
            Ok(AssistantSessionResponse {
                session: view,
                messages: messages.iter().map(Into::into).collect(),
                pending,
            })
        })
        .await;
    match loaded {
        Ok(Ok(body)) => axum::Json(body).into_response(),
        Ok(Err(error)) => crate::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("cannot read the assistant archive: {error}"),
        ),
        Err(error) => crate::error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("assistant archive task failed: {error}"),
        ),
    }
}
