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
    /// Replaces one project graph atomically and returns the stored project summary.
    pub fn upsert_graph(
        &self,
        root: &Path,
        display_root: &str,
        label: &str,
        note: &str,
        graph: &FnGraph,
    ) -> Result<ProjectSummary> {
        let summary = self.upsert_graph_from(root, display_root, label, note, graph, "manual")?;
        let key = canonical_root(root)?;
        let connection = self.lock();
        let (display_root, generated_at, updated_at) = connection.query_row(
            "SELECT display_root, generated_at, updated_at FROM projects WHERE root = ?1",
            [&key],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )?;
        Ok(ProjectSummary {
            root: key,
            display_root,
            label: label.to_owned(),
            note: note.to_owned(),
            generated_at,
            function_count: summary.function_count,
            file_count: summary.file_count,
            revision: summary.revision,
            updated_at,
        })
    }

    /// Replaces one project graph and records the function-level change ledger.
    ///
    /// `source` names the trigger (`manual`, `watcher`, `agent`, …) so the UI can
    /// explain why a revision appeared.
    pub fn upsert_graph_from(
        &self,
        root: &Path,
        display_root: &str,
        label: &str,
        note: &str,
        graph: &FnGraph,
        source: &str,
    ) -> Result<GraphChangeSummary> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let summary =
            self.upsert_graph_in(&transaction, root, display_root, label, note, graph, source)?;
        transaction.commit()?;
        Ok(summary)
    }

    /// Writes one graph inside a caller-owned transaction and records its change ledger.
    pub(crate) fn upsert_graph_in(
        &self,
        transaction: &rusqlite::Transaction<'_>,
        root: &Path,
        display_root: &str,
        label: &str,
        note: &str,
        graph: &FnGraph,
        source: &str,
    ) -> Result<GraphChangeSummary> {
        graph.validate().map_err(anyhow::Error::msg)?;
        let root = canonical_root(root)?;
        let display_root = if display_root.trim().is_empty() {
            ".".to_owned()
        } else {
            display_root.to_owned()
        };
        let file_count = graph
            .functions
            .iter()
            .map(|function| function.file_path.as_str())
            .collect::<BTreeSet<_>>()
            .len();
        let now = Utc::now().to_rfc3339();

        // Read the previous rows before they are replaced so the ledger can explain the delta.
        let existing: Option<(i64, i64, i64)> = transaction
            .query_row(
                "SELECT id, revision, file_count FROM projects WHERE root = ?1",
                [&root],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let old_functions = match existing {
            Some((project_id, _, _)) => load_stored_functions(transaction, project_id)?,
            None => Vec::new(),
        };
        let (changes, shifted) = classify_graph_changes(
            transaction,
            existing.map(|row| row.0),
            &old_functions,
            &graph.functions,
        )?;
        let stored_file_count = existing.map(|row| row.2.max(0) as usize).unwrap_or(0);
        // A rescan that finds the same functions, files, sources and lines must not
        // rewrite the graph or bump the revision, or every watcher tick would
        // invalidate UI caches.
        if changes.is_empty()
            && !shifted
            && existing.is_some()
            && old_functions.len() == graph.functions.len()
            && stored_file_count == file_count
        {
            let (project_id, revision, _) = existing.expect("checked above");
            return Ok(GraphChangeSummary {
                project_id: project_id.to_string(),
                revision,
                function_count: graph.functions.len(),
                file_count,
                added: 0,
                modified: 0,
                removed: 0,
                moved: 0,
                formatted: 0,
                unchanged: true,
                event_id: None,
                added_ids: Vec::new(),
                modified_ids: Vec::new(),
                removed_ids: Vec::new(),
                moved_ids: Vec::new(),
                formatted_ids: Vec::new(),
                changed_paths: Vec::new(),
            });
        }

        transaction.execute(
            "INSERT INTO projects
             (root, display_root, label, note, tool, schema_version, generated_at,
              function_count, file_count, revision, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1, ?10)
             ON CONFLICT(root) DO UPDATE SET
                display_root = excluded.display_root,
                label = CASE WHEN excluded.label = '' THEN projects.label ELSE excluded.label END,
                note = CASE WHEN excluded.note = '' THEN projects.note ELSE excluded.note END,
                tool = excluded.tool,
                schema_version = excluded.schema_version,
                generated_at = excluded.generated_at,
                function_count = excluded.function_count,
                file_count = excluded.file_count,
                revision = projects.revision + 1,
                updated_at = excluded.updated_at",
            params![
                root,
                display_root,
                label,
                note,
                graph.tool,
                graph.schema_version,
                graph.generated_at,
                graph.functions.len() as i64,
                file_count as i64,
                now,
            ],
        )?;
        let (project_id, revision): (i64, i64) = transaction.query_row(
            "SELECT id, revision FROM projects WHERE root = ?1",
            [&root],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;

        let mut added_ids = Vec::new();
        let mut modified_ids = Vec::new();
        let mut removed_ids = Vec::new();
        let mut moved_ids = Vec::new();
        let mut formatted_ids = Vec::new();
        for change in &changes {
            match change.change_kind.as_str() {
                "added" => added_ids.push(change.function_id.clone()),
                "modified" => modified_ids.push(change.function_id.clone()),
                "removed" => removed_ids.push(change.function_id.clone()),
                "moved" => moved_ids.push(change.function_id.clone()),
                "formatted" => formatted_ids.push(change.function_id.clone()),
                _ => {}
            }
        }
        let changed_paths: Vec<String> = changes
            .iter()
            .map(|change| change.file_path.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let event_id = if changes.is_empty() {
            None
        } else {
            let event_id = new_graph_change_id("gce");
            transaction.execute(
                "INSERT INTO graph_change_events
                 (id, project_id, revision, source, changed_paths_json, added_count,
                  modified_count, removed_count, moved_count, formatted_count, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    event_id,
                    project_id,
                    revision,
                    source,
                    serde_json::to_string(&changed_paths)?,
                    added_ids.len() as i64,
                    modified_ids.len() as i64,
                    removed_ids.len() as i64,
                    moved_ids.len() as i64,
                    formatted_ids.len() as i64,
                    now,
                ],
            )?;
            for change in &changes {
                transaction.execute(
                    "INSERT INTO graph_function_changes
                     (id, event_id, project_id, revision, function_id, function_name, file_path,
                      change_kind, added_lines, removed_lines, diff_text, prev_ast_hash,
                      next_ast_hash, changed_step_ids_json, reviewed_at, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14,
                             NULL, ?15)",
                    params![
                        new_graph_change_id("gfc"),
                        event_id,
                        project_id,
                        revision,
                        change.function_id,
                        change.function_name,
                        change.file_path,
                        change.change_kind,
                        change.added_lines,
                        change.removed_lines,
                        change.diff_text,
                        change.prev_ast_hash,
                        change.next_ast_hash,
                        change.changed_step_ids_json,
                        now,
                    ],
                )?;
            }
            // Keep the ledger small: the UI only hydrates recent unreviewed changes.
            transaction.execute(
                "DELETE FROM graph_change_events
                 WHERE project_id = ?1
                   AND id NOT IN (
                       SELECT id FROM graph_change_events
                       WHERE project_id = ?1
                       ORDER BY revision DESC, created_at DESC, id DESC
                       LIMIT 100
                   )",
                [project_id],
            )?;
            Some(event_id)
        };

        for table in [
            "parameters",
            "steps",
            "callers",
            "errors",
            "return_fields",
            "functions",
        ] {
            transaction.execute(
                &format!("DELETE FROM {table} WHERE project_id = ?1"),
                [project_id],
            )?;
        }

        for (position, function) in graph.functions.iter().enumerate() {
            transaction.execute(
                "INSERT INTO functions
                 (project_id, id, position, name, module, class_name, file_path, line, ast_hash,
                  version, runtime, purity, timeout_ms, description, source_code, returns_type,
                  permissions_json, tags_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
                params![
                    project_id,
                    function.id,
                    position as i64,
                    function.name,
                    function.module,
                    function.class_name,
                    function.file_path,
                    function.line as i64,
                    function.ast_hash,
                    function.version,
                    function.runtime,
                    purity_text(function.purity),
                    function.timeout_ms as i64,
                    function.description,
                    function.source_code,
                    function.returns.type_,
                    serde_json::to_string(&function.permissions)?,
                    serde_json::to_string(&function.tags)?,
                ],
            )?;

            for (index, parameter) in function.parameters.iter().enumerate() {
                transaction.execute(
                    "INSERT INTO parameters
                     (project_id, function_id, position, name, input_id, type, required, default_json, description)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        project_id,
                        function.id,
                        index as i64,
                        parameter.name,
                        parameter.input_id,
                        parameter.type_,
                        parameter.required as i64,
                        parameter
                            .default_value
                            .as_ref()
                            .map(serde_json::to_string)
                            .transpose()?,
                        parameter.description,
                    ],
                )?;
            }

            for (index, step) in function.steps.iter().enumerate() {
                transaction.execute(
                    "INSERT INTO steps
                     (project_id, function_id, position, id, kind, calls_fn_id, title, code,
                      inputs_json, input_ids_json, output, detail, line, end_line, code_hash)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
                    params![
                        project_id,
                        function.id,
                        index as i64,
                        step.id,
                        step_kind_text(step.kind),
                        step.calls_fn_id,
                        step.title,
                        step.code,
                        serde_json::to_string(&step.inputs)?,
                        serde_json::to_string(&step.input_ids)?,
                        step.output,
                        step.detail,
                        step.line.map(i64::from),
                        step.end_line.map(i64::from),
                        step.code_hash,
                    ],
                )?;
            }

            for (index, caller) in function.called_by.iter().enumerate() {
                transaction.execute(
                    "INSERT INTO callers
                     (project_id, function_id, position, fn_id, name, module, call_site)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        project_id,
                        function.id,
                        index as i64,
                        caller.fn_id,
                        caller.name,
                        caller.module,
                        caller.call_site,
                    ],
                )?;
            }

            for (index, error) in function.errors.iter().enumerate() {
                transaction.execute(
                    "INSERT INTO errors
                     (project_id, function_id, position, code, status, \"when\")
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        project_id,
                        function.id,
                        index as i64,
                        error.code,
                        error.status.map(i64::from),
                        error.when,
                    ],
                )?;
            }

            for (index, field) in function.returns.fields.iter().enumerate() {
                transaction.execute(
                    "INSERT INTO return_fields
                     (project_id, function_id, position, name, type)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        project_id,
                        function.id,
                        index as i64,
                        field.name,
                        field.type_,
                    ],
                )?;
            }
        }

        Ok(GraphChangeSummary {
            project_id: project_id.to_string(),
            revision,
            function_count: graph.functions.len(),
            file_count,
            added: added_ids.len(),
            modified: modified_ids.len(),
            removed: removed_ids.len(),
            moved: moved_ids.len(),
            formatted: formatted_ids.len(),
            unchanged: false,
            event_id,
            added_ids,
            modified_ids,
            removed_ids,
            moved_ids,
            formatted_ids,
            changed_paths,
        })
    }
}
