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
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        connection.execute(
            "INSERT INTO annotations
             (project_id, id, target_kind, target_id, target_name, title, body, status, author,
              author_kind, anchor_json, change_id, resolved_by, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'open', ?8, ?8, ?9, NULL, NULL, ?10, ?10)",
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
            ],
        )?;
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
            resolved_by: None,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    /// Lists annotations, optionally filtered by `open`, `stale`, `in_progress`,
    /// `resolved`, `dismissed`, `active` (`open` + `stale` + `in_progress`) or `all`.
    pub fn list_annotations(&self, root: &Path, filter: Option<&str>) -> Result<Vec<Annotation>> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let filter = filter.map(str::trim).filter(|value| !value.is_empty());
        let (clause, exact) = match filter {
            None | Some("all") => ("", None),
            Some("active") => (" AND status IN ('open', 'stale', 'in_progress')", None),
            Some(status @ ("open" | "stale" | "in_progress" | "resolved" | "dismissed")) => {
                (" AND status = ?2", Some(status))
            }
            Some(other) => bail!("unknown annotation status filter: {other}"),
        };
        let sql = format!(
            "SELECT id, target_kind, target_id, target_name, title, body, status, author,
                    change_id, resolved_by, created_at, updated_at, author_kind, anchor_json
             FROM annotations WHERE project_id = ?1{clause}
             ORDER BY created_at DESC, id DESC"
        );
        let mut statement = connection.prepare(&sql)?;
        let rows = match exact {
            Some(status) => {
                statement.query_map(params![project_id, status], annotation_from_row)?
            }
            None => statement.query_map(params![project_id], annotation_from_row)?,
        };
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Returns one annotation by id.
    pub fn get_annotation(&self, root: &Path, id: &str) -> Result<Option<Annotation>> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let annotation = connection
            .query_row(
                "SELECT id, target_kind, target_id, target_name, title, body, status, author,
                        change_id, resolved_by, created_at, updated_at, author_kind, anchor_json
                 FROM annotations WHERE project_id = ?1 AND id = ?2",
                params![project_id, id],
                annotation_from_row,
            )
            .optional()?;
        Ok(annotation)
    }

    /// Returns replies for one annotation in creation order.
    pub fn annotation_replies(
        &self,
        root: &Path,
        annotation_id: &str,
    ) -> Result<Vec<AnnotationReply>> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let mut statement = connection.prepare(
            "SELECT id, annotation_id, author, body, status, change_id, created_at
             FROM annotation_replies WHERE project_id = ?1 AND annotation_id = ?2
             ORDER BY created_at ASC, id ASC",
        )?;
        let rows = statement.query_map(
            params![project_id, annotation_id],
            annotation_reply_from_row,
        )?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Returns one annotation together with its replies.
    pub fn annotation_detail(&self, root: &Path, id: &str) -> Result<Option<AnnotationDetail>> {
        let Some(annotation) = self.get_annotation(root, id)? else {
            return Ok(None);
        };
        let replies = self.annotation_replies(root, id)?;
        Ok(Some(AnnotationDetail {
            annotation,
            replies,
        }))
    }

    /// Counts annotations by status; `active` is `open` plus `stale`.
    pub fn annotation_counts(&self, root: &Path) -> Result<AnnotationCounts> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let mut statement = connection.prepare(
            "SELECT status, COUNT(*) FROM annotations WHERE project_id = ?1 GROUP BY status",
        )?;
        let rows = statement.query_map([project_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?;
        let mut counts = AnnotationCounts::default();
        for row in rows {
            let (status, count) = row?;
            let count = usize::try_from(count).unwrap_or(0);
            match status.as_str() {
                "open" => counts.open = count,
                "stale" => counts.stale = count,
                "in_progress" => counts.in_progress = count,
                "resolved" => counts.resolved = count,
                "dismissed" => counts.dismissed = count,
                _ => {}
            }
        }
        counts.active = counts.open + counts.stale + counts.in_progress;
        Ok(counts)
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
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let changed = connection.execute(
            "UPDATE annotations SET title = ?1, body = ?2, updated_at = ?3
             WHERE project_id = ?4 AND id = ?5",
            params![title, body, Utc::now().to_rfc3339(), project_id, id],
        )?;
        if changed == 0 {
            return Ok(None);
        }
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
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let changed = connection.execute(
            "UPDATE annotations SET status = ?1, resolved_by = ?2, updated_at = ?3
             WHERE project_id = ?4 AND id = ?5",
            params![status, resolved, Utc::now().to_rfc3339(), project_id, id],
        )?;
        if changed == 0 {
            return Ok(None);
        }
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
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let existing = connection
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
        connection.execute(
            "UPDATE annotations SET status = ?1, resolved_by = NULL, updated_at = ?2
             WHERE project_id = ?3 AND id = ?4",
            params![status, Utc::now().to_rfc3339(), project_id, id],
        )?;
        drop(connection);
        self.get_annotation(root, id)
    }

    /// Appends a reply to an active annotation. Agents may only add `planned`
    /// proposals; `note` is reserved for user replies.
    pub fn add_annotation_reply(
        &self,
        root: &Path,
        annotation_id: &str,
        author: &str,
        body: &str,
        status: &str,
        change_id: Option<&str>,
    ) -> Result<AnnotationReply> {
        let author = author.trim().to_ascii_lowercase();
        if author != "user" && author != "agent" {
            bail!("annotation reply author must be user or agent");
        }
        let status = status.trim().to_ascii_lowercase();
        if status != "planned" && status != "note" {
            bail!("annotation reply status must be planned or note");
        }
        if author == "agent" && status != "planned" {
            bail!("agent annotation replies must be planned proposals");
        }
        let body = body.trim();
        if body.is_empty() {
            bail!("annotation reply body is required");
        }
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let existing = connection
            .query_row(
                "SELECT status FROM annotations WHERE project_id = ?1 AND id = ?2",
                params![project_id, annotation_id],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        let Some(existing_status) = existing else {
            bail!("unknown annotation: {annotation_id}");
        };
        if !matches!(existing_status.as_str(), "open" | "stale" | "in_progress") {
            bail!("annotation is not active: {annotation_id}");
        }
        let id = new_assistant_id("reply");
        let now = Utc::now().to_rfc3339();
        let change_id = change_id
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        connection.execute(
            "INSERT INTO annotation_replies
             (project_id, id, annotation_id, author, body, status, change_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                project_id,
                id,
                annotation_id,
                author,
                body,
                status,
                change_id,
                now
            ],
        )?;
        Ok(AnnotationReply {
            id,
            annotation_id: annotation_id.to_owned(),
            author,
            body: body.to_owned(),
            status,
            change_id,
            created_at: now,
        })
    }
}
