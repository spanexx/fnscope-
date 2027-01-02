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
    /// Creates one queued/running durable turn row and returns it.
    pub fn create_turn(
        &self,
        project_scope_id: &str,
        owner_key: &str,
        origin: Option<&str>,
        owner_kind: &str,
        status: &str,
    ) -> Result<TurnRecord> {
        let owner_key = owner_key.trim();
        if owner_key.is_empty() {
            bail!("turn owner_key must not be empty");
        }
        if !matches!(
            status,
            "queued"
                | "running"
                | "waiting"
                | "suspended"
                | "completed"
                | "interrupted"
                | "failed"
                | "cancelled"
        ) {
            bail!("unknown turn status: {status}");
        }
        let id = new_assistant_id("trn");
        let now = Utc::now().to_rfc3339();
        let started_at = (status == "running").then(|| now.clone());
        let connection = self.lock();
        connection.execute(
            "INSERT INTO turns
                 (id, project_scope_id, owner_key, origin, owner_kind, status,
                  queued_at, started_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?7)",
            params![
                &id,
                project_scope_id,
                owner_key,
                origin,
                owner_kind,
                status,
                &now,
                started_at.as_deref()
            ],
        )?;
        Ok(TurnRecord {
            id,
            project_scope_id: project_scope_id.to_owned(),
            owner_key: owner_key.to_owned(),
            origin: origin.map(str::to_owned),
            owner_kind: owner_kind.to_owned(),
            status: status.to_owned(),
            queued_at: now.clone(),
            started_at,
            finished_at: None,
            assistant_session_id: None,
            user_seq: None,
            assistant_seq: None,
            scope_id: None,
            error: None,
            updated_at: now,
        })
    }

    /// Reads one turn by id.
    pub fn get_turn(&self, id: &str) -> Result<Option<TurnRecord>> {
        let connection = self.lock();
        Ok(connection
            .query_row(
                "SELECT id, project_scope_id, owner_key, origin, owner_kind, status,
                        queued_at, started_at, finished_at, assistant_session_id,
                        user_seq, assistant_seq, scope_id, error, updated_at
                 FROM turns WHERE id = ?1",
                [id],
                map_turn_record,
            )
            .optional()?)
    }

    /// Updates a turn's lifecycle status and stamps start/finish instants.
    pub fn update_turn_status(&self, id: &str, status: &str, error: Option<&str>) -> Result<()> {
        if !matches!(
            status,
            "queued"
                | "running"
                | "waiting"
                | "suspended"
                | "completed"
                | "interrupted"
                | "failed"
                | "cancelled"
        ) {
            bail!("unknown turn status: {status}");
        }
        let connection = self.lock();
        let now = Utc::now().to_rfc3339();
        let terminal = matches!(
            status,
            "suspended" | "completed" | "interrupted" | "failed" | "cancelled"
        );
        let changed = connection.execute(
            "UPDATE turns SET
                 status = ?2,
                 started_at = CASE WHEN ?2 = 'running' THEN COALESCE(started_at, ?3) ELSE started_at END,
                 finished_at = CASE WHEN ?4 THEN COALESCE(finished_at, ?3) ELSE finished_at END,
                 error = COALESCE(?5, error),
                 updated_at = ?3
             WHERE id = ?1",
            params![id, status, &now, terminal as i64, error],
        )?;
        if changed == 0 {
            bail!("unknown turn: {id}");
        }
        if super::durability_journal::is_terminal_turn_status(status) {
            super::durability_journal::delete_turn_journal(&connection, id)?;
            super::durability_journal::write_terminal_turn_summary(&connection, id, status, error)?;
        }
        Ok(())
    }

    /// Binds a turn to its archived assistant session, message seqs and scope.
    pub fn bind_turn(
        &self,
        id: &str,
        assistant_session_id: &str,
        user_seq: i64,
        assistant_seq: i64,
        scope_id: &str,
    ) -> Result<()> {
        let connection = self.lock();
        let now = Utc::now().to_rfc3339();
        let changed = connection.execute(
            "UPDATE turns SET
                 assistant_session_id = ?2,
                 user_seq = ?3,
                 assistant_seq = ?4,
                 scope_id = ?5,
                 updated_at = ?6
             WHERE id = ?1",
            params![
                id,
                assistant_session_id,
                user_seq,
                assistant_seq,
                scope_id,
                &now
            ],
        )?;
        if changed == 0 {
            bail!("unknown turn: {id}");
        }
        Ok(())
    }

    /// Lists a project's turns oldest-first for diagnostics and tests.
    pub fn list_turns(&self, project_scope_id: &str) -> Result<Vec<TurnRecord>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, project_scope_id, owner_key, origin, owner_kind, status,
                    queued_at, started_at, finished_at, assistant_session_id,
                    user_seq, assistant_seq, scope_id, error, updated_at
             FROM turns WHERE project_scope_id = ?1
             ORDER BY queued_at ASC, id ASC",
        )?;
        let rows = statement.query_map([project_scope_id], map_turn_record)?;
        let mut turns = Vec::new();
        for row in rows {
            turns.push(row?);
        }
        Ok(turns)
    }

    /// Finds the turn that owns one archived scope, falling back to its parent scope.
    pub fn turn_for_scope(
        &self,
        assistant_session_id: &str,
        scope_id: &str,
    ) -> Result<Option<TurnRecord>> {
        let connection = self.lock();
        let read = |candidate: &str| -> Result<Option<TurnRecord>> {
            Ok(connection
                .query_row(
                    "SELECT id, project_scope_id, owner_key, origin, owner_kind, status,
                            queued_at, started_at, finished_at, assistant_session_id,
                            user_seq, assistant_seq, scope_id, error, updated_at
                     FROM turns WHERE assistant_session_id = ?1 AND scope_id = ?2
                     ORDER BY queued_at DESC, id DESC LIMIT 1",
                    params![assistant_session_id, candidate],
                    map_turn_record,
                )
                .optional()?)
        };
        if let Some(turn) = read(scope_id)? {
            return Ok(Some(turn));
        }
        if let Some((parent, _)) = scope_id.split_once('.') {
            return read(parent);
        }
        Ok(None)
    }

    /// Marks turns left queued/running by a previous process as interrupted.
    pub fn interrupt_dangling_turns(&self) -> Result<usize> {
        let connection = self.lock();
        let now = Utc::now().to_rfc3339();
        let changed = connection.execute(
            "UPDATE turns SET
                 status = 'interrupted',
                 finished_at = COALESCE(finished_at, ?1),
                 error = COALESCE(error, 'server restarted while the turn was active'),
                 updated_at = ?1
             WHERE status IN ('queued', 'running')",
            params![&now],
        )?;
        Ok(changed)
    }

    /// Resets every watcher's consecutive-turn counter for one project.
    ///
    /// A human turn starts a fresh run streak, so `max_consecutive_turns` only
    /// caps automatic continuations that happened without human activity.
    pub fn reset_watcher_turns_for_project(&self, project_scope_id: &str) -> Result<()> {
        let connection = self.lock();
        let now = Utc::now().to_rfc3339();
        connection.execute(
            "UPDATE watcher_scope_state
             SET consecutive_turns = 0, updated_at = ?2
             WHERE project_scope_id = ?1 AND consecutive_turns != 0",
            params![project_scope_id, now],
        )?;
        Ok(())
    }
}
