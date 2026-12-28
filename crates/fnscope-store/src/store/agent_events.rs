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
    /// Reads one scope by session and id.
    pub fn get_agent_scope(&self, session_id: &str, scope_id: &str) -> Result<Option<AgentScope>> {
        let connection = self.lock();
        Ok(connection
            .query_row(
                "SELECT id, session_id, assistant_seq, parent_scope_id, mode, status, title,
                        opened_at, sealed_at, seal_reason
                 FROM agent_scopes WHERE session_id = ?1 AND id = ?2",
                params![session_id, scope_id],
                map_agent_scope,
            )
            .optional()?)
    }

    /// Seals one session's scope with a final reason; sealing an already sealed scope is a no-op.
    pub fn seal_agent_scope(
        &self,
        session_id: &str,
        scope_id: &str,
        status: &str,
        reason: &str,
    ) -> Result<()> {
        if !matches!(status, "open" | "awaiting_approval" | "sealed") {
            bail!("unknown scope status: {status}");
        }
        if !matches!(
            reason,
            "final" | "cancelled" | "step_limit" | "error" | "permission_denied"
        ) {
            bail!("unknown seal reason: {reason}");
        }
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let now = Utc::now().to_rfc3339();
        let changed = transaction.execute(
            "UPDATE agent_scopes
             SET status = ?3, sealed_at = COALESCE(sealed_at, ?4), seal_reason = COALESCE(seal_reason, ?5)
             WHERE session_id = ?1 AND id = ?2",
            params![session_id, scope_id, status, &now, reason],
        )?;
        if changed == 0 {
            bail!("unknown agent scope: {scope_id}");
        }
        transaction.commit()?;
        Ok(())
    }

    /// Appends one event and allocates the next monotonic seq inside the session's scope.
    pub fn append_agent_event(
        &self,
        session_id: &str,
        scope_id: &str,
        kind: &str,
        call_id: Option<&str>,
        payload_json: &str,
    ) -> Result<AgentEvent> {
        if kind.trim().is_empty() {
            bail!("event kind must not be empty");
        }
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let seq: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM agent_events
             WHERE session_id = ?1 AND scope_id = ?2",
            params![session_id, scope_id],
            |row| row.get(0),
        )?;
        let id = new_assistant_id("ae");
        let now = Utc::now().to_rfc3339();
        transaction.execute(
            "INSERT INTO agent_events
                 (id, session_id, scope_id, seq, kind, call_id, payload_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                &id,
                session_id,
                scope_id,
                seq,
                kind,
                call_id,
                payload_json,
                &now
            ],
        )?;
        transaction.commit()?;
        Ok(AgentEvent {
            id,
            scope_id: scope_id.to_owned(),
            seq,
            kind: kind.to_owned(),
            call_id: call_id.map(str::to_owned),
            payload_json: payload_json.to_owned(),
            created_at: now,
        })
    }

    /// Lists one session scope's events after `after_seq` (0 means all), oldest first.
    pub fn list_agent_events(
        &self,
        session_id: &str,
        scope_id: &str,
        after_seq: i64,
    ) -> Result<Vec<AgentEvent>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, scope_id, seq, kind, call_id, payload_json, created_at
             FROM agent_events
             WHERE session_id = ?1 AND scope_id = ?2 AND seq > ?3
             ORDER BY seq ASC",
        )?;
        let rows =
            statement.query_map(params![session_id, scope_id, after_seq], map_agent_event)?;
        let mut events = Vec::new();
        for row in rows {
            events.push(row?);
        }
        Ok(events)
    }

    /// Appends one diagnostic trace row and allocates the next monotonic seq.
    pub fn append_agent_trace(
        &self,
        session_id: &str,
        scope_id: &str,
        stage: &str,
        message: &str,
        data_json: Option<&str>,
    ) -> Result<AgentTrace> {
        let stage = stage.trim();
        if stage.is_empty() {
            bail!("trace stage must not be empty");
        }
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let seq: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM agent_traces
             WHERE session_id = ?1 AND scope_id = ?2",
            params![session_id, scope_id],
            |row| row.get(0),
        )?;
        let now = Utc::now().to_rfc3339();
        transaction.execute(
            "INSERT INTO agent_traces
                 (session_id, scope_id, seq, stage, message, data_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![session_id, scope_id, seq, stage, message, data_json, &now],
        )?;
        transaction.commit()?;
        Ok(AgentTrace {
            scope_id: scope_id.to_owned(),
            seq,
            stage: stage.to_owned(),
            message: message.to_owned(),
            data_json: data_json.map(str::to_owned),
            created_at: now,
        })
    }

    /// Lists one session scope's trace entries after `after_seq` (0 means all), oldest first.
    pub fn list_agent_traces(
        &self,
        session_id: &str,
        scope_id: &str,
        after_seq: i64,
    ) -> Result<Vec<AgentTrace>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT scope_id, seq, stage, message, data_json, created_at
             FROM agent_traces
             WHERE session_id = ?1 AND scope_id = ?2 AND seq > ?3
             ORDER BY seq ASC",
        )?;
        let rows = statement.query_map(params![session_id, scope_id, after_seq], |row| {
            Ok(AgentTrace {
                scope_id: row.get(0)?,
                seq: row.get(1)?,
                stage: row.get(2)?,
                message: row.get(3)?,
                data_json: row.get(4)?,
                created_at: row.get(5)?,
            })
        })?;
        let mut traces = Vec::new();
        for row in rows {
            traces.push(row?);
        }
        Ok(traces)
    }

    /// Latest `TasksUpdated` payload for one assistant session, across its scopes.
    ///
    /// The task list lives in the event log, not a table; the newest event is the
    /// checklist the next turn must carry forward instead of rebuilding it.
    pub fn latest_agent_tasks(&self, session_id: &str) -> Result<Option<String>> {
        let connection = self.lock();
        let payload = connection
            .query_row(
                "SELECT e.payload_json FROM agent_events e
                 JOIN agent_scopes s ON s.session_id = e.session_id AND s.id = e.scope_id
                 WHERE s.session_id = ?1 AND e.kind = 'TasksUpdated'
                 ORDER BY e.created_at DESC, e.seq DESC
                 LIMIT 1",
                [session_id],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        Ok(payload)
    }

    /// Returns every execution scope id archived under one project root.
    ///
    /// The server uses this before forgetting a project to remove that project's
    /// spill folders without touching another project that reused `s1`, `s2`, ...
    pub fn agent_scope_ids_for_root(&self, root: &Path) -> Result<Vec<String>> {
        let Ok(key) = canonical_root(root) else {
            return Ok(Vec::new());
        };
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT s.id FROM agent_scopes s
             JOIN assistant_sessions a ON a.id = s.session_id
             WHERE a.scope_id = ?1
             ORDER BY s.assistant_seq ASC, s.id ASC",
        )?;
        let rows = statement.query_map([&key], |row| row.get::<_, String>(0))?;
        let mut ids = Vec::new();
        for row in rows {
            ids.push(row?);
        }
        Ok(ids)
    }
}
