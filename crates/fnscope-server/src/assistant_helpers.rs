use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use crate::*;
use axum::body::{Body, Bytes};
use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, Path as AxumPath, Query, Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use base64::Engine as _;
use fnscope_model::{
    DraftFnRecord, FnGraph, FnRecord, InvokeRequest, InvokeResponse, ProjectBlueprint,
    SchemaRecord, TraceEntry,
};
use fnscope_store::{
    CreateDraftOutcome, CreateSchemaOutcome, DeleteDraftOutcome, DeleteSchemaOutcome,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio_stream::wrappers::errors::BroadcastStreamRecvError;
use tokio_stream::wrappers::{BroadcastStream, ReceiverStream};
use tokio_stream::StreamExt as _;

/// Maps an engine message status onto the durable turn lifecycle.
pub(crate) fn finish_turn_status(lease: &agent::turns::TurnLease, status: &str) {
    let terminal = match status {
        "complete" | "completed" => "completed",
        "failed" => "failed",
        _ => "interrupted",
    };
    lease.finish(terminal, None);
}

/// One ask's persisted identity so the response can echo its `m<N>` refs.
pub(crate) struct ArchivedAsk {
    /// Session that owns both turns.
    pub(crate) session_id: String,
    /// Seq of the user turn.
    pub(crate) user_seq: i64,
    /// Seq of the streaming assistant placeholder.
    pub(crate) assistant_seq: i64,
    /// Session settings and culture loaded before the model call.
    pub(crate) session: fnscope_store::AssistantSession,
    /// Archive snapshot including the user turn and the streaming placeholder.
    pub(crate) messages: Vec<fnscope_store::AssistantMessage>,
}

/// Builds the cache-ordered layers for an archived ask, with recalled turns in their slot.
///
/// `question` is the full prompt tail (hidden focus and context plus the typed text);
/// `hint_question` is the typed text alone, so Memory Hints scan what the user asked
/// rather than the serialized context header.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_archived_layers(
    archived: &ArchivedAsk,
    context: &str,
    question: &str,
    hint_question: &str,
    terminal_digest: Option<&str>,
    active_ids: &[String],
    file_paths: &[String],
    recall: &[fnscope_store::AssistantMessage],
    checkpoint: Option<&assistant_memory::Checkpoint>,
) -> (String, Vec<assistant::AssistantMessage>, String) {
    let session = &archived.session;
    let ceiling = session.token_ceiling.max(1) as usize;
    // First pass finds the exact hot-window boundary without hints.
    let probe = assistant_memory::build_layers_with_checkpoint(
        session,
        &archived.messages,
        &session.culture_notes,
        &[],
        context,
        &[],
        terminal_digest,
        question,
        archived.user_seq,
        ceiling,
        checkpoint,
    );
    let hints = assistant_memory::scan_memory_hints(
        &archived.messages,
        probe.stats.hot_window_start,
        hint_question,
        active_ids,
        file_paths,
        assistant_memory::MAX_HINTS,
    );
    let layers = assistant_memory::build_layers_with_checkpoint(
        session,
        &archived.messages,
        &session.culture_notes,
        recall,
        context,
        &hints,
        terminal_digest,
        question,
        archived.user_seq,
        ceiling,
        checkpoint,
    );
    (layers.system, layers.history, layers.prompt)
}

/// Builds the quoted-reply preamble from the archive or the browser excerpt.
pub(crate) fn compose_reply_excerpt(
    archived: Option<&ArchivedAsk>,
    reply_to_seq: Option<i64>,
    reply_snippet: Option<&str>,
) -> Option<String> {
    let seq = reply_to_seq?;
    if seq <= 0 {
        return None;
    }
    let archived_text = archived.and_then(|archived| {
        archived
            .messages
            .iter()
            .find(|message| message.seq == seq)
            .map(|message| message.content.clone())
    });
    let text = archived_text.or_else(|| reply_snippet.map(str::to_owned))?;
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    Some(format!(
        "The user is replying to #m{seq}. That message said:\n{text}"
    ))
}

/// Returns the spill scope id and filename for context overflow files.
pub(crate) fn spill_context_files(archived: Option<&ArchivedAsk>) -> (String, String) {
    match archived {
        Some(archived) => (
            format!("s{}", archived.assistant_seq),
            format!("context-{}.md", archived.assistant_seq),
        ),
        None => (
            "context".to_owned(),
            format!(
                "context-{}-{}.md",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|elapsed| elapsed.as_millis())
                    .unwrap_or(0)
            ),
        ),
    }
}

/// Trims browser history for the stateless path; the archive path uses `build_layers`.
pub(crate) fn legacy_history(
    history: &[assistant::AssistantMessage],
) -> Vec<assistant::AssistantMessage> {
    history
        .iter()
        .rev()
        .take(assistant::MAX_HISTORY)
        .rev()
        .map(|message| assistant::AssistantMessage {
            role: message.role.clone(),
            content: message.content.chars().take(4_000).collect(),
        })
        .collect()
}

/// Trims and bounds an optional non-human author stamp (`watcher:<id>`).
pub(crate) fn normalize_assistant_origin(raw: Option<&str>) -> Option<String> {
    let text = raw?.trim();
    if text.is_empty() {
        return None;
    }
    Some(clip_text(text, 80))
}

/// Session key for one scope: delegates to the session module's identity seam.
pub(crate) fn session_scope_key(scope: &ScopeConfig) -> String {
    session::session_scope_key(scope)
}

/// Bounds a stored excerpt without splitting a UTF-8 character.
pub(crate) fn clip_text(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    text.chars()
        .take(limit.saturating_sub(1))
        .collect::<String>()
        + "…"
}

/// Existing archived turn re-opened after a restart instead of appending a duplicate.
#[derive(Clone, Debug)]
pub(crate) struct ResumeTarget {
    /// Assistant session that owns the archived turn.
    pub(crate) session_id: String,
    /// Archived user message seq.
    pub(crate) user_seq: i64,
    /// Archived assistant placeholder seq.
    pub(crate) assistant_seq: i64,
    /// Author stamp carried by the interrupted turn, when non-human.
    pub(crate) origin: Option<String>,
}

/// Starts a fresh archived turn or re-opens the interrupted one in place.
#[allow(clippy::too_many_arguments)]
pub(crate) fn start_ask_archive(
    store: &fnscope_store::Store,
    scope_key: &str,
    token_ceiling: i64,
    compaction_mode: &str,
    history: &[(String, String)],
    question: &str,
    reply_to_seq: Option<i64>,
    reply_snippet: Option<&str>,
    origin: Option<&str>,
    resume: Option<&ResumeTarget>,
) -> anyhow::Result<ArchivedAsk> {
    if let Some(target) = resume {
        return resume_ask(store, scope_key, target, compaction_mode);
    }
    persist_ask_start(
        store,
        scope_key,
        token_ceiling,
        compaction_mode,
        history,
        question,
        reply_to_seq,
        reply_snippet,
        origin,
    )
}

/// Re-opens the archived user/assistant rows of an interrupted turn.
fn resume_ask(
    store: &fnscope_store::Store,
    scope_key: &str,
    target: &ResumeTarget,
    _compaction_mode: &str,
) -> anyhow::Result<ArchivedAsk> {
    let session = store
        .get_assistant_session(scope_key)?
        .filter(|session| session.id == target.session_id)
        .ok_or_else(|| anyhow::anyhow!("archived session {} was not found", target.session_id))?;
    let messages = store.list_assistant_messages(&target.session_id, MAX_SESSION_MESSAGES)?;
    if !messages
        .iter()
        .any(|message| message.seq == target.user_seq && message.role == "user")
    {
        anyhow::bail!("archived user message #m{} was not found", target.user_seq);
    }
    if !messages
        .iter()
        .any(|message| message.seq == target.assistant_seq && message.role == "assistant")
    {
        anyhow::bail!(
            "archived assistant message #m{} was not found",
            target.assistant_seq
        );
    }
    store.update_assistant_message(
        &target.session_id,
        target.assistant_seq,
        "streaming",
        None,
        None,
    )?;
    if let Some(origin) = target.origin.as_deref() {
        store.set_assistant_origin(&target.session_id, target.user_seq, Some(origin))?;
        store.set_assistant_origin(&target.session_id, target.assistant_seq, Some(origin))?;
    }
    Ok(ArchivedAsk {
        session_id: target.session_id.clone(),
        user_seq: target.user_seq,
        assistant_seq: target.assistant_seq,
        session,
        messages,
    })
}

/// Persists the user turn and the streaming placeholder before the model call.
#[allow(clippy::too_many_arguments)]
pub(crate) fn persist_ask_start(
    store: &fnscope_store::Store,
    scope_key: &str,
    token_ceiling: i64,
    compaction_mode: &str,
    history: &[(String, String)],
    question: &str,
    reply_to_seq: Option<i64>,
    reply_snippet: Option<&str>,
    origin: Option<&str>,
) -> anyhow::Result<ArchivedAsk> {
    let session = store.get_or_create_assistant_session_with_defaults(
        scope_key,
        token_ceiling,
        compaction_mode,
    )?;
    // Seed the browser's in-memory turns exactly once, when the archive is empty.
    if store.list_assistant_messages(&session.id, 1)?.is_empty() {
        for (role, content) in history {
            if content.trim().is_empty() {
                continue;
            }
            let role = if role == "assistant" {
                "assistant"
            } else {
                "user"
            };
            store.append_assistant_message(&session.id, role, content, "complete", None, None)?;
        }
    }
    let user =
        store.append_assistant_message(&session.id, "user", question, "complete", None, None)?;
    if reply_to_seq.is_some() || reply_snippet.is_some() {
        store.set_assistant_reply(&session.id, user.seq, reply_to_seq, reply_snippet)?;
    }
    let assistant = store.append_assistant_message(
        &session.id,
        "assistant",
        "",
        "streaming",
        None,
        Some(&user.id),
    )?;
    if let Some(origin) = origin {
        // Stamp both halves of the turn so the archive and UI can mark it as
        // watcher-authored even after a reload.
        store.set_assistant_origin(&session.id, user.seq, Some(origin))?;
        store.set_assistant_origin(&session.id, assistant.seq, Some(origin))?;
    }
    if !origin.is_some_and(|value| value.starts_with("watcher:") || value.starts_with("wait:")) {
        crate::agent::clock_hooks::record_user_input(
            store,
            &session.scope_id,
            question,
            &session.id,
            user.seq,
        );
    }
    // One navigable tree row per project: the Project Conductor row follows the
    // newest turn's scope, so the drawer can always open the live session.
    let now = chrono::Utc::now().to_rfc3339();
    store.register_agent_session(&fnscope_store::AgentSession {
        id: String::new(),
        project_scope_id: session.scope_id.clone(),
        session_kind: "main".to_owned(),
        parent_session_id: None,
        parent_action_id: None,
        owner_key: Some("main".to_owned()),
        engine_id: String::new(),
        external_session_id: None,
        event_scope_id: format!("s{}", assistant.seq),
        label: "Project Conductor".to_owned(),
        interaction_mode: "interactive".to_owned(),
        model: None,
        thinking: None,
        status: "idle".to_owned(),
        created_at: now.clone(),
        updated_at: now,
    })?;
    let session_id = session.id.clone();
    let messages = store.list_assistant_messages(&session_id, MAX_SESSION_MESSAGES)?;
    Ok(ArchivedAsk {
        session_id,
        user_seq: user.seq,
        assistant_seq: assistant.seq,
        session,
        messages,
    })
}
