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
    /// Lists the newest change events for a project and their function rows.
    ///
    /// Events are newest first; changes inside each event are oldest first so a UI
    /// can replay them in the order they happened. `unreviewed_only` filters the
    /// function rows by `reviewed_at IS NULL`; `limit` is clamped to 1..=200.
    pub fn list_project_changes(
        &self,
        root: &Path,
        unreviewed_only: bool,
        limit: usize,
    ) -> Result<(Vec<GraphChangeEvent>, Vec<GraphFunctionChange>)> {
        let key = canonical_root(root)?;
        let limit = limit.clamp(1, 200) as i64;
        let connection = self.lock();
        let Some(project_id) = project_id_for(&connection, &key)? else {
            return Ok((Vec::new(), Vec::new()));
        };
        let mut statement = connection.prepare(
            "SELECT id, project_id, revision, source, changed_paths_json, added_count,
                    modified_count, removed_count, moved_count, formatted_count, created_at
             FROM graph_change_events
             WHERE project_id = ?1
             ORDER BY revision DESC, created_at DESC, id DESC
             LIMIT ?2",
        )?;
        let rows = statement.query_map(params![project_id, limit], |row| {
            Ok(GraphChangeEvent {
                id: row.get(0)?,
                project_id: row.get::<_, i64>(1)?.to_string(),
                revision: row.get(2)?,
                source: row.get(3)?,
                changed_paths_json: row.get(4)?,
                added_count: row.get(5)?,
                modified_count: row.get(6)?,
                removed_count: row.get(7)?,
                moved_count: row.get(8)?,
                formatted_count: row.get(9)?,
                created_at: row.get(10)?,
            })
        })?;
        let mut events = Vec::new();
        for row in rows {
            events.push(row?);
        }
        drop(statement);

        let mut changes = Vec::new();
        for event in &events {
            let mut statement = connection.prepare(
                "SELECT id, event_id, project_id, revision, function_id, function_name,
                        file_path, change_kind, added_lines, removed_lines, diff_text,
                        prev_ast_hash, next_ast_hash, changed_step_ids_json, reviewed_at,
                        created_at
                 FROM graph_function_changes
                 WHERE event_id = ?1 AND (?2 = 0 OR reviewed_at IS NULL)
                 ORDER BY created_at ASC, id ASC",
            )?;
            let rows = statement.query_map(params![event.id, unreviewed_only as i64], |row| {
                Ok(GraphFunctionChange {
                    id: row.get(0)?,
                    event_id: row.get(1)?,
                    project_id: row.get::<_, i64>(2)?.to_string(),
                    revision: row.get(3)?,
                    function_id: row.get(4)?,
                    function_name: row.get(5)?,
                    file_path: row.get(6)?,
                    change_kind: row.get(7)?,
                    added_lines: row.get(8)?,
                    removed_lines: row.get(9)?,
                    diff_text: row.get(10)?,
                    prev_ast_hash: row.get(11)?,
                    next_ast_hash: row.get(12)?,
                    changed_step_ids_json: row.get(13)?,
                    reviewed_at: row.get(14)?,
                    created_at: row.get(15)?,
                })
            })?;
            for row in rows {
                changes.push(row?);
            }
        }
        Ok((events, changes))
    }

    /// Stamps `reviewed_at` on pending changes and returns how many rows it touched.
    ///
    /// `None` reviews every unreviewed change in the project; `Some(ids)` only the
    /// rows whose function id is listed, so a UI can dismiss one badge at a time.
    pub fn mark_project_changes_reviewed(
        &self,
        root: &Path,
        function_ids: Option<&[String]>,
    ) -> Result<usize> {
        let key = canonical_root(root)?;
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let Some(project_id) = project_id_for(&transaction, &key)? else {
            return Ok(0);
        };
        let now = Utc::now().to_rfc3339();
        let reviewed = match function_ids {
            Some(ids) => {
                let mut reviewed = 0;
                {
                    let mut statement = transaction.prepare(
                        "UPDATE graph_function_changes
                         SET reviewed_at = ?1
                         WHERE project_id = ?2 AND function_id = ?3 AND reviewed_at IS NULL",
                    )?;
                    for id in ids {
                        reviewed += statement.execute(params![now, project_id, id])?;
                    }
                }
                reviewed
            }
            None => transaction.execute(
                "UPDATE graph_function_changes
                 SET reviewed_at = ?1
                 WHERE project_id = ?2 AND reviewed_at IS NULL",
                params![now, project_id],
            )?,
        };
        transaction.commit()?;
        Ok(reviewed)
    }
}
