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
    /// Inserts a schema with generated ids; a duplicate id is reported, not overwritten.
    pub fn create_schema(&self, root: &Path, schema: &SchemaRecord) -> Result<CreateSchemaOutcome> {
        let mut schema = schema.normalized();
        schema.ensure_ids();
        schema.validate().map_err(anyhow::Error::msg)?;
        let key = canonical_root(root)?;
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let Some(project_id) = project_id_for(&transaction, &key)? else {
            bail!("project is not registered: {key}");
        };
        let duplicate: bool = transaction.query_row(
            "SELECT COUNT(*) FROM schemas WHERE project_id = ?1 AND id = ?2",
            params![project_id, schema.id],
            |row| row.get::<_, i64>(0),
        )? > 0;
        if duplicate {
            return Ok(CreateSchemaOutcome::Duplicate);
        }
        let known = known_schema_ids(&transaction, project_id)?;
        validate_relation_targets(&schema, &known)?;
        let position: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(position), -1) + 1 FROM schemas WHERE project_id = ?1",
            [project_id],
            |row| row.get(0),
        )?;
        let before_schema = artifact_snapshot(&transaction, project_id, "schema", &schema.id)?;
        transaction.execute(
            "INSERT INTO schemas
             (project_id, id, position, name, description, origin, source_file, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                project_id,
                schema.id,
                position,
                schema.name,
                schema.description,
                schema.origin,
                schema.source_file,
                Utc::now().to_rfc3339(),
            ],
        )?;
        insert_schema_children(&transaction, project_id, &schema)?;
        if let Some((title, after_text)) =
            artifact_snapshot(&transaction, project_id, "schema", &schema.id)?
        {
            let before_text = before_schema.as_ref().map(|(_, text)| text.as_str());
            record_artifact_change_in(
                &transaction,
                project_id,
                "schema",
                &schema.id,
                &title,
                if before_text.is_some() {
                    "modified"
                } else {
                    "added"
                },
                before_text,
                Some(&after_text),
                "user",
            )?;
        }
        transaction.commit()?;
        Ok(CreateSchemaOutcome::Created(schema))
    }

    /// Inserts or fully replaces one schema while keeping its creation position.
    pub fn upsert_schema(&self, root: &Path, schema: &SchemaRecord) -> Result<SchemaRecord> {
        let mut schema = schema.normalized();
        schema.ensure_ids();
        schema.validate().map_err(anyhow::Error::msg)?;
        let key = canonical_root(root)?;
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let Some(project_id) = project_id_for(&transaction, &key)? else {
            bail!("project is not registered: {key}");
        };
        let known = known_schema_ids(&transaction, project_id)?;
        validate_relation_targets(&schema, &known)?;
        let existing_position: Option<i64> = transaction
            .query_row(
                "SELECT position FROM schemas WHERE project_id = ?1 AND id = ?2",
                params![project_id, schema.id],
                |row| row.get(0),
            )
            .optional()?;
        let position = match existing_position {
            Some(position) => position,
            None => transaction.query_row(
                "SELECT COALESCE(MAX(position), -1) + 1 FROM schemas WHERE project_id = ?1",
                [project_id],
                |row| row.get(0),
            )?,
        };
        let before_schema = artifact_snapshot(&transaction, project_id, "schema", &schema.id)?;
        transaction.execute(
            "INSERT INTO schemas
             (project_id, id, position, name, description, origin, source_file, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(project_id, id) DO UPDATE SET
                name = excluded.name,
                description = excluded.description,
                origin = excluded.origin,
                source_file = excluded.source_file,
                updated_at = excluded.updated_at",
            params![
                project_id,
                schema.id,
                position,
                schema.name,
                schema.description,
                schema.origin,
                schema.source_file,
                Utc::now().to_rfc3339(),
            ],
        )?;
        transaction.execute(
            "DELETE FROM schema_fields WHERE project_id = ?1 AND schema_id = ?2",
            params![project_id, schema.id],
        )?;
        transaction.execute(
            "DELETE FROM schema_relations WHERE project_id = ?1 AND schema_id = ?2",
            params![project_id, schema.id],
        )?;
        insert_schema_children(&transaction, project_id, &schema)?;
        if let Some((title, after_text)) =
            artifact_snapshot(&transaction, project_id, "schema", &schema.id)?
        {
            let before_text = before_schema.as_ref().map(|(_, text)| text.as_str());
            record_artifact_change_in(
                &transaction,
                project_id,
                "schema",
                &schema.id,
                &title,
                if before_text.is_some() {
                    "modified"
                } else {
                    "added"
                },
                before_text,
                Some(&after_text),
                "user",
            )?;
        }
        transaction.commit()?;
        Ok(schema)
    }

    /// Lists every schema for a project in creation order with its children.
    pub fn list_schemas(&self, root: &Path) -> Result<Vec<SchemaRecord>> {
        let key = canonical_root(root)?;
        let connection = self.lock();
        let Some(project_id) = project_id_for(&connection, &key)? else {
            bail!("project is not registered: {key}");
        };
        load_project_schemas(&connection, project_id)
    }

    /// Reads one schema, or `None` when the project has no such id.
    pub fn get_schema(&self, root: &Path, schema_id: &str) -> Result<Option<SchemaRecord>> {
        Ok(self
            .list_schemas(root)?
            .into_iter()
            .find(|schema| schema.id == schema_id))
    }

    /// Merges scanned candidates beside authored schemas; authored rows are never modified.
    pub fn upsert_scanned_schemas(
        &self,
        root: &Path,
        schemas: &[SchemaRecord],
        links: &[FunctionSchemaLink],
    ) -> Result<ScannedMerge> {
        let key = canonical_root(root)?;
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let Some(project_id) = project_id_for(&transaction, &key)? else {
            bail!("project is not registered: {key}");
        };
        let existing = load_project_schemas(&transaction, project_id)?;
        let mut by_source_name: BTreeMap<(String, String), usize> = BTreeMap::new();
        let mut by_name: BTreeMap<String, usize> = BTreeMap::new();
        for (index, schema) in existing.iter().enumerate() {
            if let Some(source_file) = &schema.source_file {
                by_source_name.insert(
                    (
                        source_file.to_ascii_lowercase(),
                        schema.name.to_ascii_lowercase(),
                    ),
                    index,
                );
            }
            by_name
                .entry(schema.name.to_ascii_lowercase())
                .or_insert(index);
        }

        let mut merge = ScannedMerge::default();
        let mut id_remap: BTreeMap<String, String> = BTreeMap::new();
        let now = Utc::now().to_rfc3339();
        for candidate in schemas {
            let mut candidate = candidate.clone();
            if candidate.origin.trim().is_empty() {
                candidate.origin = "scanned".to_owned();
            }
            let mut candidate = candidate.normalized();
            candidate.ensure_ids();
            candidate.validate().map_err(anyhow::Error::msg)?;
            let candidate_id = candidate.id.clone();

            let source_key = candidate.source_file.as_ref().map(|source_file| {
                (
                    source_file.to_ascii_lowercase(),
                    candidate.name.to_ascii_lowercase(),
                )
            });
            let matched = source_key
                .as_ref()
                .and_then(|key| by_source_name.get(key).copied())
                .or_else(|| by_name.get(&candidate.name.to_ascii_lowercase()).copied());

            match matched {
                Some(index) => {
                    let existing_schema = &existing[index];
                    id_remap.insert(candidate_id, existing_schema.id.clone());
                    if existing_schema.origin.eq_ignore_ascii_case("authored") {
                        merge.protected += 1;
                        continue;
                    }
                    let merged = merge_scanned_schema(existing_schema, &candidate);
                    transaction.execute(
                        "UPDATE schemas
                         SET name = ?1, description = ?2, origin = ?3, source_file = ?4,
                             updated_at = ?5
                         WHERE project_id = ?6 AND id = ?7",
                        params![
                            merged.name,
                            merged.description,
                            merged.origin,
                            merged.source_file,
                            now,
                            project_id,
                            merged.id,
                        ],
                    )?;
                    transaction.execute(
                        "DELETE FROM schema_fields WHERE project_id = ?1 AND schema_id = ?2",
                        params![project_id, merged.id],
                    )?;
                    transaction.execute(
                        "DELETE FROM schema_relations WHERE project_id = ?1 AND schema_id = ?2",
                        params![project_id, merged.id],
                    )?;
                    insert_schema_children(&transaction, project_id, &merged)?;
                    merge.updated += 1;
                }
                None => {
                    id_remap.insert(candidate_id.clone(), candidate_id.clone());
                    let position: i64 = transaction.query_row(
                        "SELECT COALESCE(MAX(position), -1) + 1 FROM schemas WHERE project_id = ?1",
                        [project_id],
                        |row| row.get(0),
                    )?;
                    transaction.execute(
                        "INSERT INTO schemas
                         (project_id, id, position, name, description, origin, source_file,
                          updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                        params![
                            project_id,
                            candidate.id,
                            position,
                            candidate.name,
                            candidate.description,
                            candidate.origin,
                            candidate.source_file,
                            now,
                        ],
                    )?;
                    insert_schema_children(&transaction, project_id, &candidate)?;
                    merge.created += 1;
                }
            }
        }

        transaction.execute(
            "DELETE FROM function_schema_links WHERE project_id = ?1",
            [project_id],
        )?;
        let known = known_schema_ids(&transaction, project_id)?;
        for link in links {
            let schema_id = id_remap
                .get(&link.schema_id)
                .cloned()
                .unwrap_or_else(|| link.schema_id.clone());
            if !known.contains(&schema_id) {
                continue;
            }
            merge.links += transaction.execute(
                "INSERT OR IGNORE INTO function_schema_links (project_id, fn_id, schema_id, kind)
                 VALUES (?1, ?2, ?3, ?4)",
                params![project_id, link.fn_id, schema_id, link.kind],
            )?;
        }
        transaction.commit()?;
        Ok(merge)
    }
}
