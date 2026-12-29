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
    /// Inserts one watcher profile, filling an empty id and empty timestamps.
    pub fn create_watcher_profile(&self, profile: &WatcherProfile) -> Result<WatcherProfile> {
        let mut profile = profile.clone();
        if profile.id.trim().is_empty() {
            profile.id = new_assistant_id("wat");
        }
        let now = Utc::now().to_rfc3339();
        if profile.created_at.trim().is_empty() {
            profile.created_at = now.clone();
        }
        if profile.updated_at.trim().is_empty() {
            profile.updated_at = now;
        }
        let connection = self.lock();
        connection.execute(
            "INSERT INTO watcher_profiles
                 (id, name, enabled, engine_id, model, thinking, instructions,
                  allowed_tools_json, mode, countdown_seconds, presence_aware,
                  max_consecutive_turns, session_policy, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                &profile.id,
                &profile.name,
                profile.enabled as i64,
                &profile.engine_id,
                &profile.model,
                &profile.thinking,
                &profile.instructions,
                &profile.allowed_tools_json,
                &profile.mode,
                profile.countdown_seconds,
                profile.presence_aware as i64,
                profile.max_consecutive_turns,
                &profile.session_policy,
                &profile.created_at,
                &profile.updated_at,
            ],
        )?;
        Ok(profile)
    }

    /// Lists every watcher profile, oldest first.
    pub fn list_watcher_profiles(&self) -> Result<Vec<WatcherProfile>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, name, enabled, engine_id, model, thinking, instructions,
                    allowed_tools_json, mode, countdown_seconds, presence_aware,
                    max_consecutive_turns, session_policy, created_at, updated_at
             FROM watcher_profiles
             ORDER BY created_at ASC, id ASC",
        )?;
        let rows = statement.query_map([], map_watcher_profile)?;
        let mut profiles = Vec::new();
        for row in rows {
            profiles.push(row?);
        }
        Ok(profiles)
    }

    /// Reads one watcher profile, or `None` when the id is unknown.
    pub fn get_watcher_profile(&self, id: &str) -> Result<Option<WatcherProfile>> {
        let connection = self.lock();
        Ok(connection
            .query_row(
                "SELECT id, name, enabled, engine_id, model, thinking, instructions,
                        allowed_tools_json, mode, countdown_seconds, presence_aware,
                        max_consecutive_turns, session_policy, created_at, updated_at
                 FROM watcher_profiles WHERE id = ?1",
                [id],
                map_watcher_profile,
            )
            .optional()?)
    }

    /// Updates only the named mutable fields of one profile and stamps `updated_at`.
    #[allow(clippy::too_many_arguments)]
    pub fn update_watcher_profile(
        &self,
        id: &str,
        name: Option<&str>,
        enabled: Option<bool>,
        engine_id: Option<&str>,
        model: Option<&str>,
        thinking: Option<&str>,
        instructions: Option<&str>,
        allowed_tools_json: Option<&str>,
        mode: Option<&str>,
        countdown_seconds: Option<i64>,
        presence_aware: Option<bool>,
        max_consecutive_turns: Option<i64>,
    ) -> Result<()> {
        let connection = self.lock();
        let now = Utc::now().to_rfc3339();
        let changed = connection.execute(
            "UPDATE watcher_profiles
             SET name = COALESCE(?2, name),
                 enabled = COALESCE(?3, enabled),
                 engine_id = COALESCE(?4, engine_id),
                 model = CASE
                     WHEN ?5 IS NULL THEN model
                     WHEN TRIM(?5) = '' THEN NULL
                     ELSE TRIM(?5)
                 END,
                 thinking = CASE
                     WHEN ?6 IS NULL THEN thinking
                     WHEN TRIM(?6) = '' THEN NULL
                     ELSE TRIM(?6)
                 END,
                 instructions = COALESCE(?7, instructions),
                 allowed_tools_json = COALESCE(?8, allowed_tools_json),
                 mode = COALESCE(?9, mode),
                 countdown_seconds = COALESCE(?10, countdown_seconds),
                 presence_aware = COALESCE(?11, presence_aware),
                 max_consecutive_turns = COALESCE(?12, max_consecutive_turns),
                 updated_at = ?13
             WHERE id = ?1",
            params![
                id,
                name,
                enabled.map(|value| value as i64),
                engine_id,
                model,
                thinking,
                instructions,
                allowed_tools_json,
                mode,
                countdown_seconds,
                presence_aware.map(|value| value as i64),
                max_consecutive_turns,
                now,
            ],
        )?;
        if changed == 0 {
            bail!("unknown watcher profile: {id}");
        }
        Ok(())
    }

    /// Deletes one watcher profile; an unknown id is a no-op and builtins are protected.
    pub fn delete_watcher_profile(&self, id: &str) -> Result<()> {
        if fnscope_model::is_builtin_watcher_id(id) {
            bail!("built-in watcher profile cannot be deleted: {id}");
        }
        let connection = self.lock();
        connection.execute("DELETE FROM watcher_profiles WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Enables or disables one watcher for a project, keeping its other state.
    pub fn set_watcher_scope_enabled(
        &self,
        project_scope_id: &str,
        watcher_id: &str,
        enabled: bool,
    ) -> Result<()> {
        let connection = self.lock();
        let now = Utc::now().to_rfc3339();
        connection.execute(
            "INSERT INTO watcher_scope_state
                 (project_scope_id, watcher_id, enabled, last_session_id,
                  consecutive_turns, last_finding, updated_at)
             VALUES (?1, ?2, ?3, NULL, 0, NULL, ?4)
             ON CONFLICT(project_scope_id, watcher_id) DO UPDATE SET
                 enabled = excluded.enabled,
                 updated_at = excluded.updated_at",
            params![project_scope_id, watcher_id, enabled as i64, now],
        )?;
        Ok(())
    }

    /// Clears a watcher's mapped session and turn counter for one project.
    pub fn reset_watcher_scope_state(
        &self,
        project_scope_id: &str,
        watcher_id: &str,
    ) -> Result<()> {
        let connection = self.lock();
        let now = Utc::now().to_rfc3339();
        connection.execute(
            "INSERT INTO watcher_scope_state
                 (project_scope_id, watcher_id, enabled, last_session_id,
                  consecutive_turns, last_finding, updated_at)
             VALUES (?1, ?2, 0, NULL, 0, NULL, ?3)
             ON CONFLICT(project_scope_id, watcher_id) DO UPDATE SET
                 last_session_id = NULL,
                 consecutive_turns = 0,
                 last_finding = NULL,
                 updated_at = excluded.updated_at",
            params![project_scope_id, watcher_id, now],
        )?;
        Ok(())
    }

    /// Records one executed watcher turn in a project without changing enablement.
    ///
    /// Creates the state row enabled when it is absent; an existing row keeps its
    /// enabled flag and only refreshes the mapped session, counter and last finding.
    pub fn record_watcher_scope_run(
        &self,
        project_scope_id: &str,
        watcher_id: &str,
        last_session_id: Option<&str>,
        consecutive_turns: i64,
        last_finding: Option<&str>,
    ) -> Result<()> {
        let connection = self.lock();
        let now = Utc::now().to_rfc3339();
        connection.execute(
            "INSERT INTO watcher_scope_state
                 (project_scope_id, watcher_id, enabled, last_session_id,
                  consecutive_turns, last_finding, updated_at)
             VALUES (?1, ?2, 1, ?3, ?4, ?5, ?6)
             ON CONFLICT(project_scope_id, watcher_id) DO UPDATE SET
                 last_session_id = excluded.last_session_id,
                 consecutive_turns = excluded.consecutive_turns,
                 last_finding = excluded.last_finding,
                 updated_at = excluded.updated_at",
            params![
                project_scope_id,
                watcher_id,
                last_session_id,
                consecutive_turns,
                last_finding,
                now
            ],
        )?;
        Ok(())
    }

    /// Records one manual watcher check without granting project enablement.
    ///
    /// A missing state row is created disabled; an existing row keeps its
    /// enabled flag and only refreshes the mapped session, counter and finding.
    pub fn record_watcher_manual_run(
        &self,
        project_scope_id: &str,
        watcher_id: &str,
        last_session_id: Option<&str>,
        consecutive_turns: i64,
        last_finding: Option<&str>,
    ) -> Result<()> {
        let connection = self.lock();
        let now = Utc::now().to_rfc3339();
        connection.execute(
            "INSERT INTO watcher_scope_state
                 (project_scope_id, watcher_id, enabled, last_session_id,
                  consecutive_turns, last_finding, updated_at)
             VALUES (?1, ?2, 0, ?3, ?4, ?5, ?6)
             ON CONFLICT(project_scope_id, watcher_id) DO UPDATE SET
                 last_session_id = excluded.last_session_id,
                 consecutive_turns = excluded.consecutive_turns,
                 last_finding = excluded.last_finding,
                 updated_at = excluded.updated_at",
            params![
                project_scope_id,
                watcher_id,
                last_session_id,
                consecutive_turns,
                last_finding,
                now
            ],
        )?;
        Ok(())
    }

    /// Lists one project's watcher states, ordered by watcher id.
    pub fn list_watcher_scope_states(
        &self,
        project_scope_id: &str,
    ) -> Result<Vec<WatcherScopeState>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT project_scope_id, watcher_id, enabled, last_session_id,
                    consecutive_turns, last_finding, updated_at
             FROM watcher_scope_state
             WHERE project_scope_id = ?1
             ORDER BY watcher_id ASC",
        )?;
        let rows = statement.query_map([project_scope_id], map_watcher_scope_state)?;
        let mut states = Vec::new();
        for row in rows {
            states.push(row?);
        }
        Ok(states)
    }

    /// Reads one watcher's state inside a project, or `None` when absent.
    pub fn get_watcher_scope_state(
        &self,
        project_scope_id: &str,
        watcher_id: &str,
    ) -> Result<Option<WatcherScopeState>> {
        let connection = self.lock();
        Ok(connection
            .query_row(
                "SELECT project_scope_id, watcher_id, enabled, last_session_id,
                        consecutive_turns, last_finding, updated_at
                 FROM watcher_scope_state
                 WHERE project_scope_id = ?1 AND watcher_id = ?2",
                params![project_scope_id, watcher_id],
                map_watcher_scope_state,
            )
            .optional()?)
    }
}
