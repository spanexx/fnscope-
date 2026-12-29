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
                    change_id, resolved_by, created_at, updated_at, author_kind, anchor_json,
                    plan_id, patch_id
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
                        change_id, resolved_by, created_at, updated_at, author_kind, anchor_json,
                        plan_id, patch_id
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
