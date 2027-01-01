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
    /// Resolves a canonical project root to its numeric store key inside a transaction.
    pub(crate) fn project_id_in(connection: &Connection, root: &Path) -> Result<i64> {
        let key = canonical_root(root)?;
        let id: Option<i64> = connection
            .query_row("SELECT id FROM projects WHERE root = ?1", [&key], |row| {
                row.get(0)
            })
            .optional()?;
        id.ok_or_else(|| anyhow!("unknown project: {key}"))
    }

    /// Reads one goal row with its normalized constraint list.
    pub(crate) fn load_goal(
        connection: &Connection,
        project_id: i64,
        goal_id: &str,
    ) -> Result<Option<GoalRecord>> {
        let row: Option<(String, String, String, String, i64, String, String)> = connection
            .query_row(
                "SELECT id, title, intent, constraints_json, revision, created_at, updated_at
                 FROM goals WHERE project_id = ?1 AND id = ?2",
                params![project_id, goal_id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                    ))
                },
            )
            .optional()?;
        Ok(row.map(
            |(id, title, intent, constraints, revision, created_at, updated_at)| GoalRecord {
                id,
                title,
                intent,
                constraints: parse_string_list(&constraints),
                revision,
                created_at,
                updated_at,
            },
        ))
    }

    /// Reads the active goal/skill row or the builtin defaults.
    pub(crate) fn load_goal_state(connection: &Connection, project_id: i64) -> Result<GoalState> {
        Ok(Self::load_goal_state_with_explicit(connection, project_id)?.0)
    }

    /// Reads the goal state plus whether the user explicitly chose its strategy.
    pub(crate) fn load_goal_state_with_explicit(
        connection: &Connection,
        project_id: i64,
    ) -> Result<(GoalState, bool)> {
        let row: Option<(Option<String>, String, String, i64)> = connection
            .query_row(
                "SELECT active_goal_id, active_skill_id, active_strategy_id,
                        active_strategy_explicit
                 FROM project_goal_state WHERE project_id = ?1",
                [project_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        Ok(match row {
            Some((active_goal_id, active_skill_id, active_strategy_id, explicit)) => (
                GoalState {
                    active_goal_id,
                    active_skill_id,
                    active_strategy_id,
                },
                explicit != 0,
            ),
            None => (GoalState::default(), false),
        })
    }

    /// Upserts the project's active goal/skill pointers, preserving the explicit-strategy flag.
    pub(crate) fn write_goal_state(
        connection: &Connection,
        project_id: i64,
        state: &GoalState,
        now: &str,
    ) -> Result<()> {
        connection.execute(
            "INSERT INTO project_goal_state
             (project_id, active_goal_id, active_skill_id, active_strategy_id, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(project_id) DO UPDATE SET
                active_goal_id = excluded.active_goal_id,
                active_skill_id = excluded.active_skill_id,
                active_strategy_id = excluded.active_strategy_id,
                updated_at = excluded.updated_at",
            params![
                project_id,
                state.active_goal_id,
                state.active_skill_id,
                state.active_strategy_id,
                now
            ],
        )?;
        Ok(())
    }

    /// Upserts goal state and records whether the strategy choice is explicit.
    pub(crate) fn write_goal_state_with_explicit(
        connection: &Connection,
        project_id: i64,
        state: &GoalState,
        explicit: bool,
        now: &str,
    ) -> Result<()> {
        connection.execute(
            "INSERT INTO project_goal_state
             (project_id, active_goal_id, active_skill_id, active_strategy_id,
              active_strategy_explicit, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(project_id) DO UPDATE SET
                active_goal_id = excluded.active_goal_id,
                active_skill_id = excluded.active_skill_id,
                active_strategy_id = excluded.active_strategy_id,
                active_strategy_explicit = excluded.active_strategy_explicit,
                updated_at = excluded.updated_at",
            params![
                project_id,
                state.active_goal_id,
                state.active_skill_id,
                state.active_strategy_id,
                if explicit { 1 } else { 0 },
                now
            ],
        )?;
        Ok(())
    }

    /// Removes one goal cache row with its revisions, plans and patches.
    pub(crate) fn delete_goal_records(
        connection: &Connection,
        project_id: i64,
        goal_id: &str,
    ) -> Result<()> {
        connection.execute(
            "DELETE FROM plan_patches WHERE project_id = ?1
             AND plan_id IN (SELECT id FROM plans WHERE project_id = ?1 AND goal_id = ?2)",
            params![project_id, goal_id],
        )?;
        connection.execute(
            "DELETE FROM plans WHERE project_id = ?1 AND goal_id = ?2",
            params![project_id, goal_id],
        )?;
        connection.execute(
            "DELETE FROM goal_revisions WHERE project_id = ?1 AND goal_id = ?2",
            params![project_id, goal_id],
        )?;
        connection.execute(
            "DELETE FROM goals WHERE project_id = ?1 AND id = ?2",
            params![project_id, goal_id],
        )?;
        Ok(())
    }

    /// Loads one plan and its ordered patches.
    pub(crate) fn load_plan(
        connection: &Connection,
        project_id: i64,
        plan_id: &str,
    ) -> Result<Option<PlanRecord>> {
        let row: Option<(String, String, String, String, i64, String, String, String)> = connection
            .query_row(
                "SELECT id, goal_id, skill_id, title, goal_revision, summary, created_at,
                            updated_at
                     FROM plans WHERE project_id = ?1 AND id = ?2",
                params![project_id, plan_id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                        row.get(7)?,
                    ))
                },
            )
            .optional()?;
        let Some((id, goal_id, skill_id, title, goal_revision, summary, created_at, updated_at)) =
            row
        else {
            return Ok(None);
        };
        let mut statement = connection.prepare(
            "SELECT id, title, summary, status, schema_ids_json, draft_ids_json, depends_on_json,
                    goal_refs_json
             FROM plan_patches WHERE project_id = ?1 AND plan_id = ?2 ORDER BY position ASC",
        )?;
        let rows = statement.query_map(params![project_id, plan_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
            ))
        })?;
        let mut patches = Vec::new();
        for row in rows {
            let (id, title, summary, status, schema_ids, draft_ids, depends_on, goal_refs) = row?;
            patches.push(PlanPatch {
                id,
                title,
                summary,
                status,
                schema_ids: parse_string_list(&schema_ids),
                draft_ids: parse_string_list(&draft_ids),
                depends_on: parse_string_list(&depends_on),
                goal_refs: serde_json::from_str(&goal_refs).unwrap_or_default(),
            });
        }
        Ok(Some(PlanRecord {
            id,
            goal_id,
            goal_revision,
            skill_id,
            title,
            summary,
            patches,
            created_at,
            updated_at,
        }))
    }
}
