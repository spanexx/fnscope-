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
    /// Advances the working-focus boundary and clears culture, keeping every message.
    pub fn reset_assistant_focus(&self, session_id: &str) -> Result<AssistantSession> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let now = Utc::now().to_rfc3339();
        let changed = transaction.execute(
            "UPDATE assistant_sessions
             SET focus_seq = COALESCE(
                     (SELECT MAX(seq) FROM assistant_messages WHERE session_id = ?1), 0),
                 culture_notes = '',
                 updated_at = ?2
             WHERE id = ?1",
            params![session_id, &now],
        )?;
        if changed == 0 {
            bail!("unknown assistant session: {session_id}");
        }
        super::orchestrator_threads::delete_repl_snapshots_for_session_on(
            &transaction,
            session_id,
        )?;
        let session = transaction
            .query_row(
                "SELECT id, scope_id, owner_key, culture_notes, compaction_mode, token_ceiling,
                        focus_seq, created_at, updated_at
                 FROM assistant_sessions WHERE id = ?1",
                [session_id],
                map_assistant_session,
            )
            .optional()?
            .context("assistant session disappeared during reset")?;
        transaction.commit()?;
        Ok(session)
    }

    /// Replaces the deterministic culture index; Clear Working Focus clears it separately.
    pub fn set_assistant_culture(&self, session_id: &str, culture_notes: &str) -> Result<()> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let now = Utc::now().to_rfc3339();
        let changed = transaction.execute(
            "UPDATE assistant_sessions
             SET culture_notes = ?2,
                 updated_at = ?3
             WHERE id = ?1",
            params![session_id, culture_notes, &now],
        )?;
        if changed == 0 {
            bail!("unknown assistant session: {session_id}");
        }
        transaction.commit()?;
        Ok(())
    }

    /// Updates the prompt budget and compaction mode, rejecting values outside the contract.
    pub fn set_assistant_settings(
        &self,
        session_id: &str,
        token_ceiling: i64,
        compaction_mode: &str,
    ) -> Result<()> {
        if !matches!(token_ceiling, 16_000 | 50_000 | 200_000) {
            bail!("token ceiling must be 16000, 50000 or 200000");
        }
        if !matches!(compaction_mode, "deterministic" | "llm") {
            bail!("compaction mode must be deterministic or llm");
        }
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let now = Utc::now().to_rfc3339();
        let changed = transaction.execute(
            "UPDATE assistant_sessions
             SET token_ceiling = ?2,
                 compaction_mode = ?3,
                 updated_at = ?4
             WHERE id = ?1",
            params![session_id, token_ceiling, compaction_mode, &now],
        )?;
        if changed == 0 {
            bail!("unknown assistant session: {session_id}");
        }
        transaction.commit()?;
        Ok(())
    }

    /// Reads the human session by its canonical scope key without creating it.
    pub fn get_assistant_session(&self, scope_id: &str) -> Result<Option<AssistantSession>> {
        self.get_assistant_session_for_owner(scope_id, MAIN_SESSION_OWNER)
    }

    /// Reads one `(scope, owner)` session without creating it.
    pub fn get_assistant_session_for_owner(
        &self,
        scope_id: &str,
        owner_key: &str,
    ) -> Result<Option<AssistantSession>> {
        let owner_key = normalize_session_owner(owner_key)?;
        let connection = self.lock();
        read_assistant_session(&connection, scope_id, &owner_key)
    }

    /// Deletes one `(scope, owner)` session, its REPL snapshots, messages and bindings.
    pub fn delete_assistant_session_for_owner(
        &self,
        scope_id: &str,
        owner_key: &str,
    ) -> Result<bool> {
        let owner_key = normalize_session_owner(owner_key)?;
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let session_ids: Vec<String> = {
            let mut statement = transaction.prepare(
                "SELECT id FROM assistant_sessions WHERE scope_id = ?1 AND owner_key = ?2",
            )?;
            let rows = statement.query_map(params![scope_id, &owner_key], |row| row.get(0))?;
            rows.collect::<rusqlite::Result<Vec<String>>>()?
        };
        for session_id in &session_ids {
            super::orchestrator_threads::delete_repl_snapshots_for_session_on(
                &transaction,
                session_id,
            )?;
        }
        let deleted = transaction.execute(
            "DELETE FROM assistant_sessions WHERE scope_id = ?1 AND owner_key = ?2",
            params![scope_id, owner_key],
        )?;
        transaction.commit()?;
        Ok(deleted > 0)
    }

    /// Returns the external session bound to one conversation for one engine.
    pub fn engine_session_id(
        &self,
        engine_id: &str,
        assistant_session_id: &str,
    ) -> Result<Option<String>> {
        Ok(self
            .read_engine_session(engine_id, assistant_session_id)?
            .map(|row| row.external_session_id))
    }

    /// Reads one full engine session binding.
    pub fn read_engine_session(
        &self,
        engine_id: &str,
        assistant_session_id: &str,
    ) -> Result<Option<EngineSessionBinding>> {
        let connection = self.lock();
        Ok(connection
            .query_row(
                "SELECT engine_id, assistant_session_id, external_session_id, directory,
                        created_at, updated_at
                 FROM engine_sessions
                 WHERE engine_id = ?1 AND assistant_session_id = ?2",
                params![engine_id, assistant_session_id],
                map_engine_session,
            )
            .optional()?)
    }

    /// Lists every engine binding for one fnscope conversation.
    pub fn list_engine_sessions(
        &self,
        assistant_session_id: &str,
    ) -> Result<Vec<EngineSessionBinding>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT engine_id, assistant_session_id, external_session_id, directory,
                    created_at, updated_at
             FROM engine_sessions
             WHERE assistant_session_id = ?1
             ORDER BY engine_id ASC",
        )?;
        let rows = statement.query_map([assistant_session_id], map_engine_session)?;
        let mut bindings = Vec::new();
        for row in rows {
            bindings.push(row?);
        }
        Ok(bindings)
    }

    /// Binds one fnscope conversation to one engine's external session (upsert).
    pub fn set_engine_session(
        &self,
        engine_id: &str,
        assistant_session_id: &str,
        external_session_id: &str,
        directory: &str,
    ) -> Result<()> {
        if engine_id.trim().is_empty()
            || assistant_session_id.trim().is_empty()
            || external_session_id.trim().is_empty()
        {
            bail!("engine, assistant and external session ids must not be empty");
        }
        let now = Utc::now().to_rfc3339();
        let connection = self.lock();
        connection.execute(
            "INSERT INTO engine_sessions
                 (engine_id, assistant_session_id, external_session_id, directory, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)
             ON CONFLICT(engine_id, assistant_session_id) DO UPDATE SET
                 external_session_id = excluded.external_session_id,
                 directory = excluded.directory,
                 updated_at = excluded.updated_at",
            params![engine_id, assistant_session_id, external_session_id, directory, now],
        )?;
        Ok(())
    }

    /// Returns the OpenCode session bound to one fnscope conversation, when any.
    pub fn opencode_session_id(&self, assistant_session_id: &str) -> Result<Option<String>> {
        self.engine_session_id("opencode", assistant_session_id)
    }

    /// Binds one fnscope conversation to its OpenCode session (legacy wrapper).
    pub fn set_opencode_session(
        &self,
        assistant_session_id: &str,
        opencode_session_id: &str,
        directory: &str,
    ) -> Result<()> {
        self.set_engine_session(
            "opencode",
            assistant_session_id,
            opencode_session_id,
            directory,
        )
    }

    /// Reads one archived message by its session-local seq.
    pub fn get_assistant_message(
        &self,
        session_id: &str,
        seq: i64,
    ) -> Result<Option<AssistantMessage>> {
        let connection = self.lock();
        Ok(connection
            .query_row(
                "SELECT id, session_id, seq, role, content, status, actions_json, source_msg_id,
                        reply_to_seq, reply_snippet, model, usage_json, duration_ms,
                        created_at, origin
                 FROM assistant_messages WHERE session_id = ?1 AND seq = ?2",
                params![session_id, seq],
                map_assistant_message,
            )
            .optional()?)
    }
}
