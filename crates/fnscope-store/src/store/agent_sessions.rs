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
    /// Creates one durable scope, or returns the existing row for the same id.
    ///
    /// Scope ids are `s<assistantSeq>` for primary turns and `s<parent>.<k>` for children.
    #[allow(clippy::too_many_arguments)]
    pub fn open_agent_scope(
        &self,
        scope_id: &str,
        session_id: &str,
        assistant_seq: i64,
        parent_scope_id: Option<&str>,
        mode: &str,
        title: &str,
    ) -> Result<AgentScope> {
        if scope_id.trim().is_empty() {
            bail!("scope id must not be empty");
        }
        if !matches!(mode, "plan" | "build" | "orchestrator") {
            bail!("unknown agent mode: {mode}");
        }
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let now = Utc::now().to_rfc3339();
        // Scope ids are per-session (`s2` in every project). Reusing an id starts
        // a new turn in that session only; other sessions keep their own rows.
        // A scope left open by a crashed process is resumed in place, so keep its
        // events; only a sealed scope starts a fresh turn.
        let existing_status: Option<String> = transaction
            .query_row(
                "SELECT status FROM agent_scopes WHERE session_id = ?1 AND id = ?2",
                params![session_id, scope_id],
                |row| row.get(0),
            )
            .optional()?;
        if existing_status.as_deref() != Some("open") {
            transaction.execute(
                "DELETE FROM agent_events WHERE session_id = ?1 AND scope_id = ?2",
                params![session_id, scope_id],
            )?;
            transaction.execute(
                "DELETE FROM agent_traces WHERE session_id = ?1 AND scope_id = ?2",
                params![session_id, scope_id],
            )?;
        }
        transaction.execute(
            "INSERT INTO agent_scopes
                 (session_id, id, assistant_seq, parent_scope_id, mode, status, title,
                  opened_at, sealed_at, seal_reason)
             VALUES (?1, ?2, ?3, ?4, ?5, 'open', ?6, ?7, NULL, NULL)
             ON CONFLICT(session_id, id) DO UPDATE SET
                assistant_seq = excluded.assistant_seq,
                parent_scope_id = excluded.parent_scope_id,
                mode = excluded.mode,
                status = 'open',
                title = excluded.title,
                opened_at = excluded.opened_at,
                sealed_at = NULL,
                seal_reason = NULL",
            params![
                session_id,
                scope_id,
                assistant_seq,
                parent_scope_id,
                mode,
                title,
                &now
            ],
        )?;
        let scope = transaction
            .query_row(
                "SELECT id, session_id, assistant_seq, parent_scope_id, mode, status, title,
                        opened_at, sealed_at, seal_reason
                 FROM agent_scopes WHERE session_id = ?1 AND id = ?2",
                params![session_id, scope_id],
                map_agent_scope,
            )
            .optional()?
            .context("agent scope disappeared during open")?;
        transaction.commit()?;
        Ok(scope)
    }

    /// Persists one "Always" allow rule for a session and tool pattern.
    pub fn add_agent_permission_rule(
        &self,
        session_id: &str,
        tool: &str,
        pattern: &str,
    ) -> Result<()> {
        if tool.trim().is_empty() || pattern.trim().is_empty() {
            bail!("permission rule tool and pattern must not be empty");
        }
        let connection = self.lock();
        connection.execute(
            "INSERT OR REPLACE INTO agent_permission_rules
                 (session_id, tool, pattern, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![session_id, tool, pattern, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    /// Reads every persisted allow rule for one session.
    pub fn list_agent_permission_rules(&self, session_id: &str) -> Result<Vec<(String, String)>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT tool, pattern FROM agent_permission_rules
             WHERE session_id = ?1 ORDER BY tool, pattern",
        )?;
        let rows = statement.query_map([session_id], |row| Ok((row.get(0)?, row.get(1)?)))?;
        let mut rules = Vec::new();
        for row in rows {
            rules.push(row?);
        }
        Ok(rules)
    }

    /// Removes every persisted allow rule for one session.
    pub fn clear_agent_permission_rules(&self, session_id: &str) -> Result<()> {
        let connection = self.lock();
        connection.execute(
            "DELETE FROM agent_permission_rules WHERE session_id = ?1",
            [session_id],
        )?;
        Ok(())
    }

    /// Registers one session in a project's session tree, upserting by owner key.
    ///
    /// A row with the same `(project_scope_id, owner_key)` keeps its id and
    /// creation instant; only its mutable fields are refreshed. An empty id is
    /// filled with a generated `fs_<hex>` value.
    pub fn register_agent_session(&self, session: &AgentSession) -> Result<AgentSession> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let now = Utc::now().to_rfc3339();
        if let Some(owner_key) = session.owner_key.as_deref() {
            let changed = transaction.execute(
                "UPDATE agent_sessions
                 SET label = ?3,
                     interaction_mode = ?4,
                     model = ?5,
                     thinking = ?6,
                     status = ?7,
                     external_session_id = ?8,
                     event_scope_id = ?9,
                     updated_at = ?10
                 WHERE project_scope_id = ?1 AND owner_key = ?2 AND engine_id = ?11",
                params![
                    &session.project_scope_id,
                    owner_key,
                    &session.label,
                    &session.interaction_mode,
                    &session.model,
                    &session.thinking,
                    &session.status,
                    &session.external_session_id,
                    &session.event_scope_id,
                    &now,
                    &session.engine_id
                ],
            )?;
            if changed > 0 {
                let stored = transaction
                    .query_row(
                        "SELECT id, project_scope_id, session_kind, parent_session_id,
                                parent_action_id, owner_key, engine_id, external_session_id,
                                event_scope_id, label, interaction_mode, model, thinking,
                                status, created_at, updated_at
                         FROM agent_sessions
                         WHERE project_scope_id = ?1 AND owner_key = ?2 AND engine_id = ?3",
                        params![&session.project_scope_id, owner_key, &session.engine_id],
                        map_agent_session,
                    )
                    .optional()?
                    .context("agent session disappeared during register")?;
                transaction.commit()?;
                return Ok(stored);
            }
        }
        let id = if session.id.trim().is_empty() {
            new_assistant_id("fs")
        } else {
            session.id.clone()
        };
        transaction.execute(
            "INSERT INTO agent_sessions
                 (id, project_scope_id, session_kind, parent_session_id, parent_action_id,
                  owner_key, engine_id, external_session_id, event_scope_id, label,
                  interaction_mode, model, thinking, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
            params![
                &id,
                &session.project_scope_id,
                &session.session_kind,
                &session.parent_session_id,
                &session.parent_action_id,
                &session.owner_key,
                &session.engine_id,
                &session.external_session_id,
                &session.event_scope_id,
                &session.label,
                &session.interaction_mode,
                &session.model,
                &session.thinking,
                &session.status,
                &session.created_at,
                &session.updated_at
            ],
        )?;
        let stored = transaction
            .query_row(
                "SELECT id, project_scope_id, session_kind, parent_session_id, parent_action_id,
                        owner_key, engine_id, external_session_id, event_scope_id, label,
                        interaction_mode, model, thinking, status, created_at, updated_at
                 FROM agent_sessions WHERE project_scope_id = ?1 AND id = ?2",
                params![&session.project_scope_id, &id],
                map_agent_session,
            )
            .optional()?
            .context("agent session disappeared during register")?;
        transaction.commit()?;
        Ok(stored)
    }

    /// Deletes one project's agent session row for an owner key, when it exists.
    pub fn delete_agent_session_by_owner(
        &self,
        project_scope_id: &str,
        owner_key: &str,
    ) -> Result<bool> {
        let connection = self.lock();
        let deleted = connection.execute(
            "DELETE FROM agent_sessions WHERE project_scope_id = ?1 AND owner_key = ?2",
            params![project_scope_id, owner_key],
        )?;
        Ok(deleted > 0)
    }

    /// Lists a project's sessions with the main session first, then created_at ascending.
    pub fn list_agent_sessions(&self, project_scope_id: &str) -> Result<Vec<AgentSession>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, project_scope_id, session_kind, parent_session_id, parent_action_id,
                    owner_key, engine_id, external_session_id, event_scope_id, label,
                    interaction_mode, model, thinking, status, created_at, updated_at
             FROM agent_sessions
             WHERE project_scope_id = ?1
             ORDER BY CASE WHEN session_kind = 'main' THEN 0 ELSE 1 END, created_at ASC",
        )?;
        let rows = statement.query_map([project_scope_id], map_agent_session)?;
        let mut sessions = Vec::new();
        for row in rows {
            sessions.push(row?);
        }
        Ok(sessions)
    }

    /// Reads one session from a project's tree by id.
    pub fn get_agent_session(
        &self,
        project_scope_id: &str,
        id: &str,
    ) -> Result<Option<AgentSession>> {
        let connection = self.lock();
        Ok(connection
            .query_row(
                "SELECT id, project_scope_id, session_kind, parent_session_id, parent_action_id,
                        owner_key, engine_id, external_session_id, event_scope_id, label,
                        interaction_mode, model, thinking, status, created_at, updated_at
                 FROM agent_sessions WHERE project_scope_id = ?1 AND id = ?2",
                params![project_scope_id, id],
                map_agent_session,
            )
            .optional()?)
    }

    /// Updates only the named mutable fields of one session and stamps `updated_at`.
    #[allow(clippy::too_many_arguments)]
    pub fn update_agent_session(
        &self,
        project_scope_id: &str,
        id: &str,
        status: Option<&str>,
        label: Option<&str>,
        external_session_id: Option<&str>,
        event_scope_id: Option<&str>,
    ) -> Result<()> {
        let connection = self.lock();
        let now = Utc::now().to_rfc3339();
        let changed = connection.execute(
            "UPDATE agent_sessions
             SET status = COALESCE(?3, status),
                 label = COALESCE(?4, label),
                 external_session_id = COALESCE(?5, external_session_id),
                 event_scope_id = COALESCE(?6, event_scope_id),
                 updated_at = ?7
             WHERE project_scope_id = ?1 AND id = ?2",
            params![
                project_scope_id,
                id,
                status,
                label,
                external_session_id,
                event_scope_id,
                now
            ],
        )?;
        if changed == 0 {
            bail!("unknown agent session: {id} in {project_scope_id}");
        }
        Ok(())
    }
}
