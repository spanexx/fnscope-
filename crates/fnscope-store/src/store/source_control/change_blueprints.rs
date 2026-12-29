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
    /// Creates a preview Change Blueprint with targeted patches only.
    pub fn create_change_blueprint(
        &self,
        root: &Path,
        input: &ChangeBlueprint,
    ) -> Result<ChangeBlueprint> {
        let title = input.title.trim();
        if title.is_empty() {
            bail!("change blueprint title is required");
        }
        if input.patches.is_empty() {
            bail!("a change blueprint preview needs at least one targeted patch");
        }
        let mut patches = Vec::with_capacity(input.patches.len());
        for (index, patch) in input.patches.iter().enumerate() {
            let file_path = patch.file_path.trim();
            if file_path.is_empty() {
                bail!("patch {} file path is required", index + 1);
            }
            if patch.old_text.is_empty() {
                bail!("patch {} needs a non-empty oldText hunk", index + 1);
            }
            if patch.base_hash.trim().is_empty() {
                bail!("patch {} needs a base hash", index + 1);
            }
            if patch.start_line.is_some() != patch.end_line.is_some()
                || matches!((patch.start_line, patch.end_line), (Some(start), Some(end)) if end < start || start == 0)
            {
                bail!("patch {} has an invalid line span", index + 1);
            }
            let id = if patch.id.trim().is_empty() {
                format!("patch-{}", index + 1)
            } else {
                patch.id.trim().to_owned()
            };
            patches.push(ChangePatch {
                id,
                file_path: file_path.to_owned(),
                base_hash: patch.base_hash.trim().to_owned(),
                start_line: patch.start_line,
                end_line: patch.end_line,
                old_text: patch.old_text.clone(),
                replacement: patch.replacement.clone(),
                status: "preview".to_owned(),
                applied_at: None,
            });
        }
        let annotation_ids: Vec<String> = input
            .annotation_ids
            .iter()
            .map(|id| id.trim().to_owned())
            .filter(|id| !id.is_empty())
            .collect();
        let plan_id = input
            .plan_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let patch_id = input
            .patch_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let strategy_id = input.strategy_id.trim();
        let id = new_assistant_id("change");
        let now = Utc::now().to_rfc3339();
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let project_id = Self::project_id_in(&transaction, root)?;
        if let Some(linked_patch) = patch_id {
            let Some(linked_plan) = plan_id else {
                bail!("change blueprint patchId requires planId: {linked_patch}");
            };
            let Some(plan) = Self::load_plan(&transaction, project_id, linked_plan)? else {
                bail!("unknown plan: {linked_plan}");
            };
            if !plan.patches.iter().any(|patch| patch.id == linked_patch) {
                bail!("unknown patch {linked_patch} in plan {linked_plan}");
            }
        } else if let Some(linked_plan) = plan_id {
            if Self::load_plan(&transaction, project_id, linked_plan)?.is_none() {
                bail!("unknown plan: {linked_plan}");
            }
        }
        transaction.execute(
            "INSERT INTO change_blueprints
             (project_id, id, title, summary, annotation_ids_json, plan_id, patch_id,
              strategy_id, status, created_by, applied_at, promoted_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'preview', 'user', NULL, NULL, ?9, ?9)",
            params![
                project_id,
                id,
                title,
                input.summary.trim(),
                serde_json::to_string(&annotation_ids)?,
                plan_id,
                patch_id,
                strategy_id,
                now,
            ],
        )?;
        for (position, patch) in patches.iter().enumerate() {
            transaction.execute(
                "INSERT INTO change_blueprint_patches
                 (project_id, blueprint_id, position, id, proposed_json, status, applied_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'preview', NULL)",
                params![
                    project_id,
                    id,
                    position as i64,
                    patch.id,
                    serde_json::to_string(patch)?,
                ],
            )?;
        }
        if let Some((title_text, after_text)) =
            artifact_snapshot(&transaction, project_id, "change_blueprint", &id)?
        {
            record_artifact_change_in(
                &transaction,
                project_id,
                "change_blueprint",
                &id,
                &title_text,
                "added",
                None,
                Some(&after_text),
                "user",
            )?;
        }
        transaction.commit()?;
        Ok(ChangeBlueprint {
            id,
            title: title.to_owned(),
            summary: input.summary.trim().to_owned(),
            annotation_ids,
            plan_id: plan_id.map(str::to_owned),
            patch_id: patch_id.map(str::to_owned),
            strategy_id: strategy_id.to_owned(),
            status: "preview".to_owned(),
            patches,
            created_by: "user".to_owned(),
            applied_at: None,
            promoted_at: None,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub(crate) fn load_change_blueprint(
        connection: &Connection,
        project_id: i64,
        id: &str,
    ) -> Result<Option<ChangeBlueprint>> {
        let row = connection
            .query_row(
                "SELECT id, title, summary, annotation_ids_json, status, created_by,
                        applied_at, promoted_at, created_at, updated_at, plan_id, patch_id,
                        strategy_id
                 FROM change_blueprints WHERE project_id = ?1 AND id = ?2",
                params![project_id, id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, Option<String>>(6)?,
                        row.get::<_, Option<String>>(7)?,
                        row.get::<_, String>(8)?,
                        row.get::<_, String>(9)?,
                        row.get::<_, Option<String>>(10)?,
                        row.get::<_, Option<String>>(11)?,
                        row.get::<_, String>(12)?,
                    ))
                },
            )
            .optional()?;
        let Some((
            id,
            title,
            summary,
            annotation_ids_json,
            status,
            created_by,
            applied_at,
            promoted_at,
            created_at,
            updated_at,
            plan_id,
            patch_id,
            strategy_id,
        )) = row
        else {
            return Ok(None);
        };
        let mut statement = connection.prepare(
            "SELECT id, proposed_json, status, applied_at FROM change_blueprint_patches
             WHERE project_id = ?1 AND blueprint_id = ?2 ORDER BY position ASC",
        )?;
        let patch_rows = statement.query_map(params![project_id, id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })?;
        let mut patches = Vec::new();
        for row in patch_rows {
            let (patch_id, proposed_json, patch_status, patch_applied_at) = row?;
            let mut patch: ChangePatch = serde_json::from_str(&proposed_json).unwrap_or_default();
            patch.id = patch_id;
            patch.status = patch_status;
            patch.applied_at = patch_applied_at;
            patches.push(patch);
        }
        Ok(Some(ChangeBlueprint {
            id,
            title,
            summary,
            annotation_ids: serde_json::from_str(&annotation_ids_json).unwrap_or_default(),
            plan_id,
            patch_id,
            strategy_id,
            status,
            patches,
            created_by,
            applied_at,
            promoted_at,
            created_at,
            updated_at,
        }))
    }

    /// Lists Change Blueprints newest first, optionally filtered by status.
    pub fn list_change_blueprints(
        &self,
        root: &Path,
        filter: Option<&str>,
    ) -> Result<Vec<ChangeBlueprint>> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let filter = filter.map(str::trim).filter(|value| !value.is_empty());
        let (clause, exact) = match filter {
            None | Some("all") => ("", None),
            Some(status @ ("preview" | "applied" | "promoted" | "rejected" | "stale")) => {
                (" AND status = ?2", Some(status))
            }
            Some(other) => bail!("unknown change blueprint status filter: {other}"),
        };
        let sql = format!(
            "SELECT id FROM change_blueprints WHERE project_id = ?1{clause}
             ORDER BY created_at DESC, id DESC"
        );
        let mut statement = connection.prepare(&sql)?;
        let ids: Vec<String> = match exact {
            Some(status) => statement
                .query_map(params![project_id, status], |row| row.get(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?,
            None => statement
                .query_map(params![project_id], |row| row.get(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?,
        };
        let mut out = Vec::new();
        for id in ids {
            if let Some(blueprint) = Self::load_change_blueprint(&connection, project_id, &id)? {
                out.push(blueprint);
            }
        }
        Ok(out)
    }

    /// Reads one Change Blueprint with its patches.
    pub fn get_change_blueprint(&self, root: &Path, id: &str) -> Result<Option<ChangeBlueprint>> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        Self::load_change_blueprint(&connection, project_id, id)
    }

    /// Counts Change Blueprints by status.
    pub fn change_blueprint_counts(&self, root: &Path) -> Result<ChangeCounts> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let mut statement = connection.prepare(
            "SELECT status, COUNT(*) FROM change_blueprints WHERE project_id = ?1 GROUP BY status",
        )?;
        let rows = statement.query_map([project_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?;
        let mut counts = ChangeCounts::default();
        for row in rows {
            let (status, count) = row?;
            let count = usize::try_from(count).unwrap_or(0);
            match status.as_str() {
                "preview" => counts.preview = count,
                "applied" => counts.applied = count,
                "promoted" => counts.promoted = count,
                "rejected" => counts.rejected = count,
                "stale" => counts.stale = count,
                _ => {}
            }
        }
        Ok(counts)
    }

    /// Moves a Change Blueprint to a new status; `applied` also stamps patches.
    pub fn update_change_blueprint_status(
        &self,
        root: &Path,
        id: &str,
        status: &str,
    ) -> Result<Option<ChangeBlueprint>> {
        let status = status.trim().to_ascii_lowercase();
        if !matches!(
            status.as_str(),
            "preview" | "applied" | "promoted" | "rejected" | "stale"
        ) {
            bail!("unknown change blueprint status: {status}");
        }
        let now = Utc::now().to_rfc3339();
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let project_id = Self::project_id_in(&transaction, root)?;
        let exists: bool = transaction.query_row(
            "SELECT COUNT(*) FROM change_blueprints WHERE project_id = ?1 AND id = ?2",
            params![project_id, id],
            |row| row.get::<_, i64>(0),
        )? > 0;
        if !exists {
            return Ok(None);
        }
        let before_change = artifact_snapshot(&transaction, project_id, "change_blueprint", id)?;
        match status.as_str() {
            "applied" => {
                transaction.execute(
                    "UPDATE change_blueprints
                     SET status = 'applied', applied_at = ?1, updated_at = ?1
                     WHERE project_id = ?2 AND id = ?3",
                    params![now, project_id, id],
                )?;
                transaction.execute(
                    "UPDATE change_blueprint_patches SET status = 'applied', applied_at = ?1
                     WHERE project_id = ?2 AND blueprint_id = ?3",
                    params![now, project_id, id],
                )?;
            }
            "promoted" => {
                transaction.execute(
                    "UPDATE change_blueprints
                     SET status = 'promoted', promoted_at = ?1, updated_at = ?1
                     WHERE project_id = ?2 AND id = ?3",
                    params![now, project_id, id],
                )?;
            }
            "rejected" | "stale" => {
                transaction.execute(
                    "UPDATE change_blueprints SET status = ?1, updated_at = ?2
                     WHERE project_id = ?3 AND id = ?4",
                    params![status, now, project_id, id],
                )?;
                if status == "stale" {
                    transaction.execute(
                        "UPDATE change_blueprint_patches SET status = 'stale'
                         WHERE project_id = ?1 AND blueprint_id = ?2 AND status = 'preview'",
                        params![project_id, id],
                    )?;
                }
            }
            _ => {
                transaction.execute(
                    "UPDATE change_blueprints SET status = ?1, updated_at = ?2
                     WHERE project_id = ?3 AND id = ?4",
                    params![status, now, project_id, id],
                )?;
            }
        }
        if let Some((title_text, after_text)) =
            artifact_snapshot(&transaction, project_id, "change_blueprint", id)?
        {
            let before_text = before_change.as_ref().map(|(_, text)| text.as_str());
            record_artifact_change_in(
                &transaction,
                project_id,
                "change_blueprint",
                id,
                &title_text,
                "modified",
                before_text,
                Some(&after_text),
                "user",
            )?;
        }
        transaction.commit()?;
        drop(connection);
        self.get_change_blueprint(root, id)
    }
}
