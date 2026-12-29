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
    /// Inserts a draft with generated ids; a duplicate id is reported, not overwritten.
    pub fn create_draft(&self, root: &Path, draft: &DraftFnRecord) -> Result<CreateDraftOutcome> {
        let mut draft = draft.normalized();
        draft.ensure_ids();
        draft.validate().map_err(anyhow::Error::msg)?;
        let key = canonical_root(root)?;
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let Some(project_id) = project_id_for(&transaction, &key)? else {
            bail!("project is not registered: {key}");
        };
        let duplicate: bool = transaction.query_row(
            "SELECT COUNT(*) FROM draft_functions WHERE project_id = ?1 AND id = ?2",
            params![project_id, draft.id],
            |row| row.get::<_, i64>(0),
        )? > 0;
        if duplicate {
            return Ok(CreateDraftOutcome::Duplicate);
        }
        let known_schemas = known_schema_ids(&transaction, project_id)?;
        let known_drafts = known_draft_ids(&transaction, project_id, None)?;
        validate_draft_edge_targets(&draft, &known_schemas, &known_drafts)?;
        let position: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(position), -1) + 1 FROM draft_functions WHERE project_id = ?1",
            [project_id],
            |row| row.get(0),
        )?;
        let errors = serde_json::to_string(&draft.errors).context("encoding draft errors")?;
        let before_draft = artifact_snapshot(&transaction, project_id, "draft", &draft.id)?;
        transaction.execute(
            "INSERT INTO draft_functions
             (project_id, id, position, kind, name, module, description, returns, errors_json,
              updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                project_id,
                draft.id,
                position,
                draft.kind,
                draft.name,
                draft.module,
                draft.description,
                draft.returns,
                errors,
                Utc::now().to_rfc3339(),
            ],
        )?;
        insert_draft_children(&transaction, project_id, &draft)?;
        if let Some((title, after_text)) =
            artifact_snapshot(&transaction, project_id, "draft", &draft.id)?
        {
            let before_text = before_draft.as_ref().map(|(_, text)| text.as_str());
            record_artifact_change_in(
                &transaction,
                project_id,
                "draft",
                &draft.id,
                &title,
                "added",
                before_text,
                Some(&after_text),
                "user",
            )?;
        }
        transaction.commit()?;
        Ok(CreateDraftOutcome::Created(draft))
    }

    /// Inserts or fully replaces one draft while keeping its creation position.
    pub fn upsert_draft(&self, root: &Path, draft: &DraftFnRecord) -> Result<DraftFnRecord> {
        let mut draft = draft.normalized();
        draft.ensure_ids();
        draft.validate().map_err(anyhow::Error::msg)?;
        let key = canonical_root(root)?;
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let Some(project_id) = project_id_for(&transaction, &key)? else {
            bail!("project is not registered: {key}");
        };
        let known_schemas = known_schema_ids(&transaction, project_id)?;
        let known_drafts = known_draft_ids(&transaction, project_id, Some(&draft.id))?;
        validate_draft_edge_targets(&draft, &known_schemas, &known_drafts)?;
        let existing_position: Option<i64> = transaction
            .query_row(
                "SELECT position FROM draft_functions WHERE project_id = ?1 AND id = ?2",
                params![project_id, draft.id],
                |row| row.get(0),
            )
            .optional()?;
        let position = match existing_position {
            Some(position) => position,
            None => transaction.query_row(
                "SELECT COALESCE(MAX(position), -1) + 1 FROM draft_functions WHERE project_id = ?1",
                [project_id],
                |row| row.get(0),
            )?,
        };
        let errors = serde_json::to_string(&draft.errors).context("encoding draft errors")?;
        let before_draft = artifact_snapshot(&transaction, project_id, "draft", &draft.id)?;
        transaction.execute(
            "INSERT INTO draft_functions
             (project_id, id, position, kind, name, module, description, returns, errors_json,
              updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(project_id, id) DO UPDATE SET
                kind = excluded.kind,
                name = excluded.name,
                module = excluded.module,
                description = excluded.description,
                returns = excluded.returns,
                errors_json = excluded.errors_json,
                updated_at = excluded.updated_at",
            params![
                project_id,
                draft.id,
                position,
                draft.kind,
                draft.name,
                draft.module,
                draft.description,
                draft.returns,
                errors,
                Utc::now().to_rfc3339(),
            ],
        )?;
        transaction.execute(
            "DELETE FROM draft_fn_inputs WHERE project_id = ?1 AND fn_id = ?2",
            params![project_id, draft.id],
        )?;
        transaction.execute(
            "DELETE FROM draft_fn_steps WHERE project_id = ?1 AND fn_id = ?2",
            params![project_id, draft.id],
        )?;
        transaction.execute(
            "DELETE FROM fn_schema_edges WHERE project_id = ?1 AND fn_id = ?2",
            params![project_id, draft.id],
        )?;
        insert_draft_children(&transaction, project_id, &draft)?;
        if let Some((title, after_text)) =
            artifact_snapshot(&transaction, project_id, "draft", &draft.id)?
        {
            let before_text = before_draft.as_ref().map(|(_, text)| text.as_str());
            record_artifact_change_in(
                &transaction,
                project_id,
                "draft",
                &draft.id,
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
        Ok(draft)
    }

    /// Lists every draft for a project in creation order with its children.
    pub fn list_drafts(&self, root: &Path) -> Result<Vec<DraftFnRecord>> {
        let key = canonical_root(root)?;
        let connection = self.lock();
        let Some(project_id) = project_id_for(&connection, &key)? else {
            bail!("project is not registered: {key}");
        };
        let mut drafts = Vec::new();
        {
            let mut statement = connection.prepare(
                "SELECT id, kind, name, module, description, returns, errors_json
                 FROM draft_functions WHERE project_id = ?1 ORDER BY position, id",
            )?;
            let rows = statement.query_map([project_id], |row| {
                let errors_json: String = row.get(6)?;
                Ok(DraftFnRecord {
                    id: row.get(0)?,
                    kind: row.get(1)?,
                    name: row.get(2)?,
                    module: row.get(3)?,
                    description: row.get(4)?,
                    inputs: Vec::new(),
                    steps: Vec::new(),
                    returns: row.get(5)?,
                    errors: serde_json::from_str(&errors_json).unwrap_or_default(),
                    edges: Vec::new(),
                })
            })?;
            for row in rows {
                drafts.push(row?);
            }
        }
        let mut inputs_by: BTreeMap<String, Vec<DraftFnInput>> = BTreeMap::new();
        {
            let mut statement = connection.prepare(
                "SELECT fn_id, id, name, field_type, required, default_value
                 FROM draft_fn_inputs WHERE project_id = ?1 ORDER BY position",
            )?;
            let rows = statement.query_map([project_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    DraftFnInput {
                        id: row.get(1)?,
                        name: row.get(2)?,
                        field_type: row.get(3)?,
                        required: row.get::<_, i64>(4)? != 0,
                        default: row.get(5)?,
                    },
                ))
            })?;
            for row in rows {
                let (fn_id, input) = row?;
                inputs_by.entry(fn_id).or_default().push(input);
            }
        }
        let mut steps_by: BTreeMap<String, Vec<DraftFnStep>> = BTreeMap::new();
        {
            let mut statement = connection.prepare(
                "SELECT fn_id, id, title, detail, code, language
                 FROM draft_fn_steps WHERE project_id = ?1 ORDER BY position",
            )?;
            let rows = statement.query_map([project_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    DraftFnStep {
                        id: row.get(1)?,
                        title: row.get(2)?,
                        detail: row.get(3)?,
                        code: row.get(4)?,
                        language: row.get(5)?,
                    },
                ))
            })?;
            for row in rows {
                let (fn_id, step) = row?;
                steps_by.entry(fn_id).or_default().push(step);
            }
        }
        let mut edges_by: BTreeMap<String, Vec<FnSchemaEdge>> = BTreeMap::new();
        {
            let mut statement = connection.prepare(
                "SELECT fn_id, id, target_kind, target_id, kind, label
                 FROM fn_schema_edges WHERE project_id = ?1 ORDER BY position",
            )?;
            let rows = statement.query_map([project_id], |row| {
                let fn_id: String = row.get(0)?;
                Ok((
                    fn_id.clone(),
                    FnSchemaEdge {
                        id: row.get(1)?,
                        fn_id,
                        target_kind: row.get(2)?,
                        target_id: row.get(3)?,
                        kind: row.get(4)?,
                        label: row.get(5)?,
                    },
                ))
            })?;
            for row in rows {
                let (fn_id, edge) = row?;
                edges_by.entry(fn_id).or_default().push(edge);
            }
        }
        for draft in &mut drafts {
            draft.inputs = inputs_by.remove(&draft.id).unwrap_or_default();
            draft.steps = steps_by.remove(&draft.id).unwrap_or_default();
            draft.edges = edges_by.remove(&draft.id).unwrap_or_default();
        }
        Ok(drafts)
    }

    /// Reads one draft, or `None` when the project has no such id.
    pub fn get_draft(&self, root: &Path, fn_id: &str) -> Result<Option<DraftFnRecord>> {
        Ok(self
            .list_drafts(root)?
            .into_iter()
            .find(|draft| draft.id == fn_id))
    }

    /// Removes one draft and all of its child rows.
    pub fn delete_draft(&self, root: &Path, fn_id: &str) -> Result<DeleteDraftOutcome> {
        let key = canonical_root(root)?;
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let Some(project_id) = project_id_for(&transaction, &key)? else {
            return Ok(DeleteDraftOutcome::NotFound);
        };
        let existing: Option<DraftFnRecord> = transaction
            .query_row(
                "SELECT id, kind, name, module, description, returns, errors_json
                 FROM draft_functions WHERE project_id = ?1 AND id = ?2",
                params![project_id, fn_id],
                |row| {
                    let errors_json: String = row.get(6)?;
                    Ok(DraftFnRecord {
                        id: row.get(0)?,
                        kind: row.get(1)?,
                        name: row.get(2)?,
                        module: row.get(3)?,
                        description: row.get(4)?,
                        inputs: Vec::new(),
                        steps: Vec::new(),
                        returns: row.get(5)?,
                        errors: serde_json::from_str(&errors_json).unwrap_or_default(),
                        edges: Vec::new(),
                    })
                },
            )
            .optional()?;
        let Some(mut draft) = existing else {
            return Ok(DeleteDraftOutcome::NotFound);
        };
        draft.inputs = load_draft_inputs(&transaction, project_id, fn_id)?;
        draft.steps = load_draft_steps(&transaction, project_id, fn_id)?;
        draft.edges = load_draft_edges(&transaction, project_id, fn_id)?;
        let before_draft = artifact_snapshot(&transaction, project_id, "draft", fn_id)?;
        transaction.execute(
            "DELETE FROM draft_fn_inputs WHERE project_id = ?1 AND fn_id = ?2",
            params![project_id, fn_id],
        )?;
        transaction.execute(
            "DELETE FROM draft_fn_steps WHERE project_id = ?1 AND fn_id = ?2",
            params![project_id, fn_id],
        )?;
        transaction.execute(
            "DELETE FROM fn_schema_edges WHERE project_id = ?1 AND fn_id = ?2",
            params![project_id, fn_id],
        )?;
        transaction.execute(
            "DELETE FROM draft_functions WHERE project_id = ?1 AND id = ?2",
            params![project_id, fn_id],
        )?;
        if let Some((title, before_text)) = before_draft {
            record_artifact_change_in(
                &transaction,
                project_id,
                "draft",
                fn_id,
                &title,
                "removed",
                Some(&before_text),
                None,
                "user",
            )?;
        }
        transaction.commit()?;
        Ok(DeleteDraftOutcome::Deleted(draft))
    }
}
