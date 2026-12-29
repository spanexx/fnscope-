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
    /// Creates the folder when missing and stores a blueprint without replacing a scanned graph.
    pub fn create_project(
        &self,
        path: &Path,
        blueprint: &ProjectBlueprint,
    ) -> Result<ProjectSummary> {
        // Normalize and validate first so no blank or unsafe value can reach storage.
        let blueprint = blueprint.normalized();
        blueprint.validate().map_err(anyhow::Error::msg)?;

        if !path.exists() {
            fs::create_dir_all(path)
                .with_context(|| format!("creating project directory {}", path.display()))?;
        }
        let canonical = fs::canonicalize(path)
            .with_context(|| format!("resolving project root {}", path.display()))?;
        if !canonical.is_dir() {
            bail!("project path {} is not a directory", canonical.display());
        }
        let root = root_text(&canonical);
        let display_root = canonical
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| ".".to_owned());
        let now = Utc::now().to_rfc3339();

        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let existing: Option<i64> = transaction
            .query_row("SELECT id FROM projects WHERE root = ?1", [&root], |row| {
                row.get(0)
            })
            .optional()?;

        // An existing scan keeps its graph; only the blueprint metadata is refreshed.
        let summary = match existing {
            Some(project_id) => {
                transaction.execute(
                    "UPDATE projects SET label = ?1, note = ?2, updated_at = ?3 WHERE id = ?4",
                    params![
                        blueprint.name,
                        blueprint.notes.as_deref().unwrap_or(""),
                        now,
                        project_id,
                    ],
                )?;
                let (stored_display, generated_at, function_count, file_count, revision) =
                    transaction.query_row(
                        "SELECT display_root, generated_at, function_count, file_count, revision
                         FROM projects WHERE id = ?1",
                        [project_id],
                        |row| {
                            Ok((
                                row.get::<_, String>(0)?,
                                row.get::<_, String>(1)?,
                                row.get::<_, i64>(2)?,
                                row.get::<_, i64>(3)?,
                                row.get::<_, i64>(4)?,
                            ))
                        },
                    )?;
                ProjectSummary {
                    root: root.clone(),
                    display_root: stored_display,
                    label: blueprint.name.clone(),
                    note: blueprint.notes.clone().unwrap_or_default(),
                    generated_at,
                    function_count: function_count.max(0) as usize,
                    file_count: file_count.max(0) as usize,
                    revision,
                    updated_at: now.clone(),
                }
            }
            None => {
                let graph = FnGraph {
                    tool: "fnscope".to_owned(),
                    schema_version: "1.0.0".to_owned(),
                    generated_at: now.clone(),
                    root_dir: root.clone(),
                    functions: Vec::new(),
                };
                let summary = self.upsert_graph_in(
                    &transaction,
                    Path::new(&root),
                    &display_root,
                    &blueprint.name,
                    blueprint.notes.as_deref().unwrap_or(""),
                    &graph,
                    "manual",
                )?;
                ProjectSummary {
                    root: root.clone(),
                    display_root: display_root.clone(),
                    label: blueprint.name.clone(),
                    note: blueprint.notes.clone().unwrap_or_default(),
                    generated_at: now.clone(),
                    function_count: summary.function_count,
                    file_count: summary.file_count,
                    revision: summary.revision,
                    updated_at: now.clone(),
                }
            }
        };

        let project_id: i64 =
            transaction.query_row("SELECT id FROM projects WHERE root = ?1", [&root], |row| {
                row.get(0)
            })?;
        let before_blueprint = artifact_snapshot(&transaction, project_id, "blueprint", &root)?;
        transaction.execute(
            "INSERT INTO blueprints
             (project_id, name, language, framework, database, notes, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(project_id) DO UPDATE SET
                name = excluded.name,
                language = excluded.language,
                framework = excluded.framework,
                database = excluded.database,
                notes = excluded.notes,
                updated_at = excluded.updated_at",
            params![
                project_id,
                blueprint.name,
                blueprint.language,
                blueprint.framework,
                blueprint.database,
                blueprint.notes,
                now,
            ],
        )?;
        if let Some((title, after_text)) =
            artifact_snapshot(&transaction, project_id, "blueprint", &root)?
        {
            let before_text = before_blueprint.as_ref().map(|(_, text)| text.as_str());
            let change_kind = if before_text.is_some() {
                "modified"
            } else {
                "added"
            };
            record_artifact_change_in(
                &transaction,
                project_id,
                "blueprint",
                &root,
                &title,
                change_kind,
                before_text,
                Some(&after_text),
                "user",
            )?;
        }
        transaction.commit()?;
        drop(connection);
        let root_path = Path::new(&root);
        let _ = self.adopt_goal_file(root_path)?;
        let _ = self.adopt_skill_files(root_path)?;
        write_skill_file(root_path, &default_skill())?;

        Ok(summary)
    }

    /// Reads the blueprint for a canonical project root.
    pub fn blueprint(&self, path: &Path) -> Result<Option<ProjectBlueprint>> {
        let key = canonical_root(path)?;
        let connection = self.lock();
        let blueprint = connection
            .query_row(
                "SELECT name, language, framework, database, notes
                 FROM blueprints
                 WHERE project_id = (SELECT id FROM projects WHERE root = ?1)",
                [&key],
                |row| {
                    Ok(ProjectBlueprint {
                        name: row.get(0)?,
                        language: row.get(1)?,
                        framework: row.get(2)?,
                        database: row.get(3)?,
                        notes: row.get(4)?,
                    })
                },
            )
            .optional()?;
        Ok(blueprint)
    }

    /// Loads the blueprint, schemas and drafts for one project in one call.
    ///
    /// The three lists are read under separate connections; the snapshot is a
    /// point-in-time view for a read-only check and never writes.
    pub fn blueprint_snapshot(&self, root: &Path) -> Result<BlueprintSnapshot> {
        Ok(BlueprintSnapshot {
            blueprint: self.blueprint(root)?,
            schemas: self.list_schemas(root)?,
            drafts: self.list_drafts(root)?,
        })
    }
}
