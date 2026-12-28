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

impl Store {
    /// Returns the scope's human assistant session, creating it with contract defaults.
    pub fn get_or_create_assistant_session(&self, scope_id: &str) -> Result<AssistantSession> {
        self.get_or_create_assistant_session_with_defaults(scope_id, 200_000, "deterministic")
    }

    /// Creates a session for the human thread with supplied defaults, never rewriting existing rows.
    pub fn get_or_create_assistant_session_with_defaults(
        &self,
        scope_id: &str,
        token_ceiling: i64,
        compaction_mode: &str,
    ) -> Result<AssistantSession> {
        self.get_or_create_assistant_session_for_owner_with_defaults(
            scope_id,
            MAIN_SESSION_OWNER,
            token_ceiling,
            compaction_mode,
        )
    }

    /// Returns the session for one `(scope, owner)`, creating it with contract defaults.
    pub fn get_or_create_assistant_session_for_owner(
        &self,
        scope_id: &str,
        owner_key: &str,
    ) -> Result<AssistantSession> {
        self.get_or_create_assistant_session_for_owner_with_defaults(
            scope_id,
            owner_key,
            200_000,
            "deterministic",
        )
    }

    /// Creates a session for one `(scope, owner)`, never rewriting an existing row.
    pub fn get_or_create_assistant_session_for_owner_with_defaults(
        &self,
        scope_id: &str,
        owner_key: &str,
        token_ceiling: i64,
        compaction_mode: &str,
    ) -> Result<AssistantSession> {
        if !matches!(token_ceiling, 16_000 | 50_000 | 200_000) {
            bail!("token ceiling must be 16000, 50000 or 200000");
        }
        if !matches!(compaction_mode, "deterministic" | "llm") {
            bail!("compaction mode must be deterministic or llm");
        }
        let owner_key = normalize_session_owner(owner_key)?;
        let mut connection = self.lock();
        if let Some(session) = read_assistant_session(&connection, scope_id, &owner_key)? {
            return Ok(session);
        }
        let transaction = connection.transaction()?;
        let now = Utc::now().to_rfc3339();
        transaction.execute(
            "INSERT INTO assistant_sessions
                 (id, scope_id, owner_key, culture_notes, compaction_mode, token_ceiling,
                  focus_seq, created_at, updated_at)
             VALUES (?1, ?2, ?3, '', ?4, ?5, 0, ?6, ?6)
             ON CONFLICT(scope_id, owner_key) DO NOTHING",
            params![
                new_assistant_id("as"),
                scope_id,
                owner_key,
                compaction_mode,
                token_ceiling,
                now
            ],
        )?;
        let session = read_assistant_session(&transaction, scope_id, &owner_key)?
            .context("assistant session disappeared during create")?;
        transaction.commit()?;
        Ok(session)
    }

    /// Appends one turn and allocates the next monotonic seq inside the transaction.
    pub fn append_assistant_message(
        &self,
        session_id: &str,
        role: &str,
        content: &str,
        status: &str,
        actions_json: Option<&str>,
        source_msg_id: Option<&str>,
    ) -> Result<AssistantMessage> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let seq: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM assistant_messages WHERE session_id = ?1",
            [session_id],
            |row| row.get(0),
        )?;
        let id = new_assistant_id("am");
        let now = Utc::now().to_rfc3339();
        transaction.execute(
            "INSERT INTO assistant_messages
                 (id, session_id, seq, role, content, status, actions_json, source_msg_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                &id,
                session_id,
                seq,
                role,
                content,
                status,
                actions_json,
                source_msg_id,
                &now
            ],
        )?;
        let touched = transaction.execute(
            "UPDATE assistant_sessions SET updated_at = ?2 WHERE id = ?1",
            params![session_id, &now],
        )?;
        if touched == 0 {
            bail!("unknown assistant session: {session_id}");
        }
        transaction.commit()?;
        Ok(AssistantMessage {
            id,
            session_id: session_id.to_owned(),
            seq,
            role: role.to_owned(),
            content: content.to_owned(),
            status: status.to_owned(),
            actions_json: actions_json.map(str::to_owned),
            source_msg_id: source_msg_id.map(str::to_owned),
            created_at: now,
            reply_to_seq: None,
            reply_snippet: None,
            model: None,
            usage_json: None,
            duration_ms: None,
            origin: None,
        })
    }

    /// Stamps one archived message with the author when it was not the human.
    pub fn set_assistant_origin(
        &self,
        session_id: &str,
        seq: i64,
        origin: Option<&str>,
    ) -> Result<()> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let changed = transaction.execute(
            "UPDATE assistant_messages
             SET origin = ?3
             WHERE session_id = ?1 AND seq = ?2",
            params![session_id, seq, origin],
        )?;
        if changed == 0 {
            bail!(
                "unknown assistant message: {} in {session_id}",
                message_ref(seq)
            );
        }
        transaction.commit()?;
        Ok(())
    }

    /// Records which `#mN` a user turn replies to, with a frozen excerpt.
    pub fn set_assistant_reply(
        &self,
        session_id: &str,
        seq: i64,
        reply_to_seq: Option<i64>,
        snippet: Option<&str>,
    ) -> Result<()> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let changed = transaction.execute(
            "UPDATE assistant_messages
             SET reply_to_seq = ?3, reply_snippet = ?4
             WHERE session_id = ?1 AND seq = ?2",
            params![session_id, seq, reply_to_seq, snippet],
        )?;
        if changed == 0 {
            bail!(
                "unknown assistant message: {} in {session_id}",
                message_ref(seq)
            );
        }
        transaction.commit()?;
        Ok(())
    }

    /// Marks assistant placeholders left `streaming` by a dead process as interrupted.
    pub fn interrupt_streaming_assistant_messages(&self) -> Result<usize> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let changed = transaction.execute(
            "UPDATE assistant_messages SET status = 'interrupted' WHERE status = 'streaming'",
            [],
        )?;
        transaction.commit()?;
        Ok(changed)
    }

    /// Updates one placeholder's content, actions and status; absent fields are kept.
    pub fn update_assistant_message(
        &self,
        session_id: &str,
        seq: i64,
        status: &str,
        content: Option<&str>,
        actions_json: Option<&str>,
    ) -> Result<()> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let changed = transaction.execute(
            "UPDATE assistant_messages
             SET status = ?3,
                 content = COALESCE(?4, content),
                 actions_json = COALESCE(?5, actions_json)
             WHERE session_id = ?1 AND seq = ?2",
            params![session_id, seq, status, content, actions_json],
        )?;
        if changed == 0 {
            bail!(
                "unknown assistant message: {} in {session_id}",
                message_ref(seq)
            );
        }
        let now = Utc::now().to_rfc3339();
        transaction.execute(
            "UPDATE assistant_sessions SET updated_at = ?2 WHERE id = ?1",
            params![session_id, &now],
        )?;
        transaction.commit()?;
        Ok(())
    }

    /// Records the model, usage and wall time of one assistant turn.
    pub fn set_assistant_message_meta(
        &self,
        session_id: &str,
        seq: i64,
        model: Option<&str>,
        usage_json: Option<&str>,
        duration_ms: Option<i64>,
    ) -> Result<()> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let changed = transaction.execute(
            "UPDATE assistant_messages
             SET model = ?3, usage_json = ?4, duration_ms = ?5
             WHERE session_id = ?1 AND seq = ?2",
            params![session_id, seq, model, usage_json, duration_ms],
        )?;
        if changed == 0 {
            bail!(
                "unknown assistant message: {} in {session_id}",
                message_ref(seq)
            );
        }
        transaction.commit()?;
        Ok(())
    }

    /// Lists a session oldest-first, so callers can build a chronological window.
    pub fn list_assistant_messages(
        &self,
        session_id: &str,
        limit: usize,
    ) -> Result<Vec<AssistantMessage>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, session_id, seq, role, content, status, actions_json, source_msg_id,
                    reply_to_seq, reply_snippet, model, usage_json, duration_ms,
                    created_at, origin
             FROM assistant_messages
             WHERE session_id = ?1
             ORDER BY seq ASC
             LIMIT ?2",
        )?;
        let rows = statement.query_map(params![session_id, limit as i64], map_assistant_message)?;
        let mut messages = Vec::new();
        for row in rows {
            messages.push(row?);
        }
        Ok(messages)
    }

    /// Resolves one `session.recall` lookup against the archive.
    ///
    /// Ids win over a range, and a range wins over a text query. Every shape returns
    /// rows oldest-first; a text query keeps the earliest `limit` matches (default 10)
    /// so repeated identical asks see the same slice. The payload is capped at ~15K
    /// tokens, invalid refs are skipped, and wrong input never fails the turn.
    pub fn recall_assistant_messages(
        &self,
        session_id: &str,
        query: &RecallQuery,
    ) -> Result<Vec<AssistantMessage>> {
        let connection = self.lock();
        let mut selected = if !query.ids.is_empty() {
            let radius = query.radius.min(10) as i64;
            let mut by_seq = BTreeMap::new();
            for reference in &query.ids {
                let Some(seq) = parse_message_ref(reference) else {
                    continue;
                };
                let from = seq.saturating_sub(radius);
                let to = seq.saturating_add(radius);
                for message in select_assistant_range(&connection, session_id, from, to)? {
                    by_seq.entry(message.seq).or_insert(message);
                }
            }
            by_seq.into_values().collect()
        } else if query.from.is_some() || query.to.is_some() {
            let from = query
                .from
                .as_deref()
                .and_then(parse_message_ref)
                .unwrap_or(1);
            let to = query
                .to
                .as_deref()
                .and_then(parse_message_ref)
                .unwrap_or(from);
            if to < from {
                Vec::new()
            } else {
                select_assistant_range(&connection, session_id, from, to)?
            }
        } else if let Some(text) = query
            .query
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
        {
            let limit = query.limit.unwrap_or(10).clamp(1, 50) as i64;
            let pattern = format!("%{}%", escape_like(&text.to_lowercase()));
            let mut statement = connection.prepare(
                "SELECT id, session_id, seq, role, content, status, actions_json, source_msg_id,
                        reply_to_seq, reply_snippet, model, usage_json, duration_ms,
                        created_at, origin
                 FROM assistant_messages
                 WHERE session_id = ?1 AND LOWER(content) LIKE ?2 ESCAPE '\\'
                 ORDER BY seq ASC
                 LIMIT ?3",
            )?;
            let rows =
                statement.query_map(params![session_id, pattern, limit], map_assistant_message)?;
            let mut messages = Vec::new();
            for row in rows {
                messages.push(row?);
            }
            messages
        } else {
            Vec::new()
        };

        selected.sort_by_key(|message| message.seq);
        let mut selected = cap_recall(selected);
        if !query.include_actions {
            for message in &mut selected {
                message.actions_json = None;
            }
        }
        Ok(selected)
    }
}
