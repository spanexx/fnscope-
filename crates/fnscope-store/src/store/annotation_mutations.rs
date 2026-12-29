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

/// Records a modified annotation snapshot after a status/link mutation.
fn record_annotation_snapshot_change(
    connection: &Connection,
    project_id: i64,
    id: &str,
    before: Option<&(String, String)>,
    _apply: Option<&str>,
    source: &str,
) -> Result<()> {
    if let Some((title, after_text)) = artifact_snapshot(connection, project_id, "annotation", id)?
    {
        let before_text = before.map(|(_, text)| text.as_str());
        record_artifact_change_in(
            connection,
            project_id,
            "annotation",
            id,
            &title,
            if before_text.is_some() {
                "modified"
            } else {
                "added"
            },
            before_text,
            Some(&after_text),
            source,
        )?;
    }
    Ok(())
}

impl Store {
    /// Creates a user-owned annotation; agents use `create_annotation_note`.
    pub fn create_annotation(&self, root: &Path, input: &Annotation) -> Result<Annotation> {
        self.create_annotation_with_author(root, input, "user")
    }

    /// Creates an open assistant-authored annotation note for follow-up work.
    pub fn create_annotation_note(&self, root: &Path, input: &Annotation) -> Result<Annotation> {
        self.create_annotation_with_author(root, input, "agent")
    }

    /// Shared creator; `author` is fixed by the calling route or tool, never input.
    pub(crate) fn create_annotation_with_author(
        &self,
        root: &Path,
        input: &Annotation,
        author: &str,
    ) -> Result<Annotation> {
        let target_kind = input.target_kind.trim().to_ascii_lowercase();
        if !matches!(
            target_kind.as_str(),
            "schema" | "draft" | "function" | "type" | "project"
        ) {
            bail!("annotation target kind must be schema, draft, function, type or project");
        }
        let target_id = input.target_id.trim();
        if target_id.is_empty() {
            bail!("annotation target id is required");
        }
        let title = input.title.trim();
        let body = input.body.trim();
        if title.is_empty() || body.is_empty() {
            bail!("annotation title and body are required");
        }
        let anchor = normalize_annotation_anchor(input.anchor.as_ref())?;
        let anchor_json = anchor.as_ref().map(serde_json::to_string).transpose()?;
        let id = new_assistant_id("annotation");
        let now = Utc::now().to_rfc3339();
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let project_id = Self::project_id_in(&transaction, root)?;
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
        transaction.execute(
            "INSERT INTO annotations
             (project_id, id, target_kind, target_id, target_name, title, body, status, author,
              author_kind, anchor_json, change_id, resolved_by, created_at, updated_at,
              plan_id, patch_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'open', ?8, ?8, ?9, NULL, NULL, ?10, ?10, ?11, ?12)",
            params![
                project_id,
                id,
                target_kind,
                target_id,
                input
                    .target_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|text| !text.is_empty()),
                title,
                body,
                author,
                anchor_json,
                now,
                plan_id,
                patch_id,
            ],
        )?;
        if let Some((title_text, after_text)) =
            artifact_snapshot(&transaction, project_id, "annotation", &id)?
        {
            record_artifact_change_in(
                &transaction,
                project_id,
                "annotation",
                &id,
                &title_text,
                "added",
                None,
                Some(&after_text),
                author,
            )?;
        }
        transaction.commit()?;
        Ok(Annotation {
            id,
            target_kind,
            target_id: target_id.to_owned(),
            target_name: input
                .target_name
                .as_deref()
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_owned),
            title: title.to_owned(),
            body: body.to_owned(),
            status: "open".to_owned(),
            author: author.to_owned(),
            author_kind: author.to_owned(),
            anchor,
            change_id: None,
            plan_id: plan_id.map(str::to_owned),
            patch_id: patch_id.map(str::to_owned),
            resolved_by: None,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    /// Updates the user-editable title and body of one annotation.
    pub fn update_annotation(
        &self,
        root: &Path,
        id: &str,
        title: &str,
        body: &str,
    ) -> Result<Option<Annotation>> {
        let title = title.trim();
        let body = body.trim();
        if title.is_empty() || body.is_empty() {
            bail!("annotation title and body are required");
        }
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let project_id = Self::project_id_in(&transaction, root)?;
        let before_annotation = artifact_snapshot(&transaction, project_id, "annotation", id)?;
        let changed = transaction.execute(
            "UPDATE annotations SET title = ?1, body = ?2, updated_at = ?3
             WHERE project_id = ?4 AND id = ?5",
            params![title, body, Utc::now().to_rfc3339(), project_id, id],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        if let Some((title_text, after_text)) =
            artifact_snapshot(&transaction, project_id, "annotation", id)?
        {
            let before_text = before_annotation.as_ref().map(|(_, text)| text.as_str());
            record_artifact_change_in(
                &transaction,
                project_id,
                "annotation",
                id,
                &title_text,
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
        drop(connection);
        self.get_annotation(root, id)
    }

    /// Sets an annotation status; `resolved_by` is `user` or `apply`, never `agent`.
    pub fn set_annotation_status(
        &self,
        root: &Path,
        id: &str,
        status: &str,
        resolved_by: Option<&str>,
    ) -> Result<Option<Annotation>> {
        let status = status.trim().to_ascii_lowercase();
        if !matches!(
            status.as_str(),
            "open" | "stale" | "in_progress" | "resolved" | "dismissed"
        ) {
            bail!("unknown annotation status: {status}");
        }
        let resolved = if status == "resolved" {
            let by = resolved_by
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or("user");
            if by != "apply" && by != "user" {
                bail!("resolved_by must be user or apply");
            }
            Some(by.to_owned())
        } else {
            None
        };
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let project_id = Self::project_id_in(&transaction, root)?;
        let before_annotation = artifact_snapshot(&transaction, project_id, "annotation", id)?;
        let changed = transaction.execute(
            "UPDATE annotations SET status = ?1, resolved_by = ?2, updated_at = ?3
             WHERE project_id = ?4 AND id = ?5",
            params![status, resolved, Utc::now().to_rfc3339(), project_id, id],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        record_annotation_snapshot_change(
            &transaction,
            project_id,
            id,
            before_annotation.as_ref(),
            resolved.as_deref().filter(|value| *value == "apply"),
            "user",
        )?;
        transaction.commit()?;
        drop(connection);
        self.get_annotation(root, id)
    }

    /// Agent-scoped status change: only the agent's own notes may move between
    /// `open` and `in_progress`, starting from one of those two states. Humans
    /// keep `resolved`/`dismissed` (and any other status they set) even for
    /// agent-authored notes.
    pub fn set_annotation_status_by_agent(
        &self,
        root: &Path,
        id: &str,
        status: &str,
    ) -> Result<Option<Annotation>> {
        let status = status.trim().to_ascii_lowercase();
        if !matches!(status.as_str(), "open" | "in_progress") {
            bail!("agents may only set annotation status to open or in_progress");
        }
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let project_id = Self::project_id_in(&transaction, root)?;
        let existing = transaction
            .query_row(
                "SELECT author, status FROM annotations WHERE project_id = ?1 AND id = ?2",
                params![project_id, id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()?;
        let Some((author, current)) = existing else {
            return Ok(None);
        };
        if author != "agent" {
            bail!("agents may only change status of annotations they authored");
        }
        if !matches!(current.as_str(), "open" | "in_progress") {
            bail!("agents may only move their own open or in_progress notes");
        }
        let before_annotation = artifact_snapshot(&transaction, project_id, "annotation", id)?;
        transaction.execute(
            "UPDATE annotations SET status = ?1, resolved_by = NULL, updated_at = ?2
             WHERE project_id = ?3 AND id = ?4",
            params![status, Utc::now().to_rfc3339(), project_id, id],
        )?;
        record_annotation_snapshot_change(
            &transaction,
            project_id,
            id,
            before_annotation.as_ref(),
            None,
            "agent",
        )?;
        transaction.commit()?;
        drop(connection);
        self.get_annotation(root, id)
    }
}
