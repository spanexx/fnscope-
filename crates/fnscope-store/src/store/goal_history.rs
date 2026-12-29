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
    /// Returns every revision of one goal in ascending revision order.
    pub fn goal_revisions(&self, root: &Path, goal_id: &str) -> Result<Vec<GoalRevision>> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let mut statement = connection.prepare(
            "SELECT id, goal_id, revision, title, intent, constraints_json, status, author,
                    note, created_at
             FROM goal_revisions WHERE project_id = ?1 AND goal_id = ?2
             ORDER BY revision ASC",
        )?;
        let rows = statement.query_map(params![project_id, goal_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, String>(9)?,
            ))
        })?;
        let mut revisions = Vec::new();
        for row in rows {
            let (
                id,
                goal_id,
                revision,
                title,
                intent,
                constraints,
                status,
                author,
                note,
                created_at,
            ) = row?;
            revisions.push(GoalRevision {
                id,
                goal_id,
                revision,
                title,
                intent,
                constraints: parse_string_list(&constraints),
                status,
                author,
                note,
                created_at,
            });
        }
        Ok(revisions)
    }

    /// Deletes one goal with its revisions, plans and patches.
    pub fn delete_goal(&self, root: &Path, goal_id: &str) -> Result<bool> {
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, root)?;
        let exists: Option<i64> = tx
            .query_row(
                "SELECT 1 FROM goals WHERE project_id = ?1 AND id = ?2",
                params![project_id, goal_id],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Ok(false);
        }
        let before_goal = artifact_snapshot(&tx, project_id, "goal", goal_id)?;
        tx.execute(
            "DELETE FROM plan_patches WHERE project_id = ?1
             AND plan_id IN (SELECT id FROM plans WHERE project_id = ?1 AND goal_id = ?2)",
            params![project_id, goal_id],
        )?;
        tx.execute(
            "DELETE FROM plans WHERE project_id = ?1 AND goal_id = ?2",
            params![project_id, goal_id],
        )?;
        tx.execute(
            "DELETE FROM goal_revisions WHERE project_id = ?1 AND goal_id = ?2",
            params![project_id, goal_id],
        )?;
        tx.execute(
            "DELETE FROM goals WHERE project_id = ?1 AND id = ?2",
            params![project_id, goal_id],
        )?;
        let state = Self::load_goal_state(&tx, project_id)?;
        if state.active_goal_id.as_deref() == Some(goal_id) {
            let next: Option<String> = tx
                .query_row(
                    "SELECT id FROM goals WHERE project_id = ?1 ORDER BY created_at DESC, id DESC LIMIT 1",
                    [project_id],
                    |row| row.get(0),
                )
                .optional()?;
            let next_state = GoalState {
                active_goal_id: next,
                active_skill_id: state.active_skill_id,
                active_strategy_id: state.active_strategy_id,
            };
            let now = Utc::now().to_rfc3339();
            Self::write_goal_state(&tx, project_id, &next_state, &now)?;
        }
        if let Some((title, before_text)) = before_goal {
            record_artifact_change_in(
                &tx,
                project_id,
                "goal",
                goal_id,
                &title,
                "removed",
                Some(&before_text),
                None,
                "user",
            )?;
        }
        tx.commit()?;
        drop(connection);
        self.sync_goal_file_with(root, true)?;
        let canonical = canonical_root(root)?;
        ignore_unowned_goal_file(Path::new(&canonical))?;
        Ok(true)
    }
}
