use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex, MutexGuard,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::*;
use anyhow::{anyhow, bail, Context, Result};
use chrono::Utc;
use fnscope_model::{
    builtin_skill, builtin_skills, default_skill, is_builtin_skill_id, skill_folder_slug,
    skill_slug, Annotation, AnnotationAnchor, AnnotationCounts, AnnotationDetail, AnnotationReply,
    BlueprintSnapshot, CallerRef, ChangeBlueprint, ChangeCounts, ChangePatch, DraftFnInput,
    DraftFnRecord, DraftFnStep, EnrichCache, EnrichEntry, ErrorSpec, FnGraph, FnRecord,
    FnSchemaEdge, FunctionSchemaLink, GoalContext, GoalRecord, GoalRevision, GoalState, Parameter,
    PlanPatch, PlanRecord, ProjectBlueprint, Purity, ReturnField, ReturnShape, ScannedMerge,
    SchemaField, SchemaRecord, SchemaRelation, SkillRecord, Step, StepKind, SymbolBreadcrumb,
    TypeDefinition, DEFAULT_SKILL_ID, GOAL_FILE_PATH,
};
use rusqlite::{params, Connection, OptionalExtension};

/// Prompt-share cap for one recall payload, matching the builder's recall slot.
pub(crate) const RECALL_TOKEN_CAP: usize = 15_000;

/// Monotonic suffix so ids stay unique even within one nanosecond.
pub(crate) static ASSISTANT_ID_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Builds a locally unique `as_<hex>` / `am_<hex>` id.
pub(crate) fn new_assistant_id(prefix: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let counter = ASSISTANT_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}_{nanos:032x}{counter:04x}")
}

/// Trims one session owner key, rejecting an empty key.
pub(crate) fn normalize_session_owner(owner_key: &str) -> Result<String> {
    let owner = owner_key.trim();
    if owner.is_empty() {
        bail!("assistant session owner must not be empty");
    }
    Ok(owner.to_owned())
}

/// Resolves the owner key of an assistant session, defaulting to `main` for fixtures.
pub(crate) fn session_owner_key_in(
    connection: &Connection,
    assistant_session_id: &str,
) -> Result<String> {
    let owner: Option<String> = connection
        .query_row(
            "SELECT owner_key FROM assistant_sessions WHERE id = ?1",
            [assistant_session_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(owner
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "main".to_owned()))
}

/// Reads one session by scope and owner, or `None` when it has never been created.
pub(crate) fn read_assistant_session(
    connection: &Connection,
    scope_id: &str,
    owner_key: &str,
) -> Result<Option<AssistantSession>> {
    // Existing callers pass canonical main or normalized owners; normalize here too
    // so a direct read with surrounding whitespace still resolves the same row.
    let owner_key = normalize_session_owner(owner_key)?;
    Ok(connection
        .query_row(
            "SELECT id, scope_id, owner_key, culture_notes, compaction_mode, token_ceiling,
                    focus_seq, created_at, updated_at
             FROM assistant_sessions WHERE scope_id = ?1 AND owner_key = ?2",
            params![scope_id, owner_key],
            map_assistant_session,
        )
        .optional()?)
}

/// Maps one `assistant_sessions` row without hiding column mistakes.
pub(crate) fn map_assistant_session(row: &rusqlite::Row<'_>) -> rusqlite::Result<AssistantSession> {
    Ok(AssistantSession {
        id: row.get(0)?,
        scope_id: row.get(1)?,
        owner_key: row.get(2)?,
        culture_notes: row.get(3)?,
        compaction_mode: row.get(4)?,
        token_ceiling: row.get(5)?,
        focus_seq: row.get(6)?,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

/// Maps one `assistant_messages` row in the shared column order.
pub(crate) fn map_assistant_message(row: &rusqlite::Row<'_>) -> rusqlite::Result<AssistantMessage> {
    Ok(AssistantMessage {
        id: row.get(0)?,
        session_id: row.get(1)?,
        seq: row.get(2)?,
        role: row.get(3)?,
        content: row.get(4)?,
        status: row.get(5)?,
        actions_json: row.get(6)?,
        source_msg_id: row.get(7)?,
        reply_to_seq: row.get(8)?,
        reply_snippet: row.get(9)?,
        model: row.get(10)?,
        usage_json: row.get(11)?,
        duration_ms: row.get(12)?,
        created_at: row.get(13)?,
        origin: row.get(14)?,
    })
}

/// Selects one inclusive seq window oldest-first for a recall lookup.
pub(crate) fn select_assistant_range(
    connection: &Connection,
    session_id: &str,
    from: i64,
    to: i64,
) -> Result<Vec<AssistantMessage>> {
    let mut statement = connection.prepare(
        "SELECT id, session_id, seq, role, content, status, actions_json, source_msg_id,
                reply_to_seq, reply_snippet, model, usage_json, duration_ms,
                created_at, origin
         FROM assistant_messages
         WHERE session_id = ?1 AND seq BETWEEN ?2 AND ?3
         ORDER BY seq ASC",
    )?;
    let rows = statement.query_map(params![session_id, from, to], map_assistant_message)?;
    let mut messages = Vec::new();
    for row in rows {
        messages.push(row?);
    }
    Ok(messages)
}

/// Keeps chronological rows until the recall budget, always keeping the first.
pub(crate) fn cap_recall(messages: Vec<AssistantMessage>) -> Vec<AssistantMessage> {
    let mut kept = Vec::new();
    let mut used = 0usize;
    for message in messages {
        let cost = (message.content.chars().count() + 3) / 4;
        if !kept.is_empty() && used + cost > RECALL_TOKEN_CAP {
            break;
        }
        used += cost;
        kept.push(message);
    }
    kept
}

/// Escapes LIKE wildcards so a user query only matches its literal text.
pub(crate) fn escape_like(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if matches!(character, '\\' | '%' | '_') {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}
