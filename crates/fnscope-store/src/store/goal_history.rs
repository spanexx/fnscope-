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

/// Text snapshot shape shared by goal artifact diffs.
fn goal_snapshot_text(title: &str, intent: &str, constraints_json: &str) -> String {
    format!("title: {title}\nintent: {intent}\nconstraints: {constraints_json}\n")
}

impl Store {
    /// Approves a proposed revision, updates the live goal/file and records the Source Control change.
    pub fn approve_goal_edit(
        &self,
        root: &Path,
        goal_id: &str,
        revision: i64,
    ) -> Result<Option<GoalRecord>> {
        let project_root = PathBuf::from(canonical_root(root)?);
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, root)?;
        let Some(existing) = Self::load_goal(&tx, project_id, goal_id)? else {
            return Ok(None);
        };
        let before_goal = artifact_snapshot(&tx, project_id, "goal", goal_id)?;
        let proposal: Option<(String, String, String, String)> = tx
            .query_row(
                "SELECT title, intent, constraints_json, author FROM goal_revisions
                 WHERE project_id = ?1 AND goal_id = ?2 AND revision = ?3 AND status = 'proposed'",
                params![project_id, goal_id, revision],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        let Some((title, intent, constraints_json, author)) = proposal else {
            return Ok(None);
        };
        let constraints = parse_string_list(&constraints_json);
        let now = Utc::now().to_rfc3339();
        let approved = GoalRecord {
            id: existing.id,
            title: title.clone(),
            intent: intent.clone(),
            constraints,
            revision,
            created_at: existing.created_at,
            updated_at: now.clone(),
        };
        let active = Self::load_goal_state(&tx, project_id)?
            .active_goal_id
            .as_deref()
            == Some(goal_id);
        if active {
            write_goal_file(&project_root, Some(&approved), true)?;
        }
        tx.execute(
            "UPDATE goal_revisions SET status = 'approved'
             WHERE project_id = ?1 AND goal_id = ?2 AND revision = ?3",
            params![project_id, goal_id, revision],
        )?;
        tx.execute(
            "UPDATE goals SET title = ?1, intent = ?2, constraints_json = ?3, revision = ?4,
                              updated_at = ?5
             WHERE project_id = ?6 AND id = ?7",
            params![
                title,
                intent,
                constraints_json,
                revision,
                now,
                project_id,
                goal_id
            ],
        )?;
        if let Some((title_text, after_text)) = artifact_snapshot(&tx, project_id, "goal", goal_id)?
        {
            let before_text = before_goal.as_ref().map(|(_, text)| text.as_str());
            let source = if author.trim().is_empty() {
                "user"
            } else {
                author.trim()
            };
            record_artifact_change_in(
                &tx,
                project_id,
                "goal",
                goal_id,
                &title_text,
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
        tx.commit()?;
        Ok(Some(approved))
    }

    /// Lists proposed goal revisions as pending Source Control artifact rows.
    ///
    /// Proposals are not stored in `source_control_artifacts`; deriving them from
    /// `goal_revisions` keeps Source Control in step with approval and rejection.
    pub fn pending_goal_proposal_changes(
        &self,
        root: &Path,
        limit: usize,
    ) -> Result<Vec<SourceControlArtifactChange>> {
        let key = canonical_root(root)?;
        let limit = limit.clamp(1, 200) as i64;
        let connection = self.lock();
        let Some(project_id) = project_id_for(&connection, &key)? else {
            return Ok(Vec::new());
        };
        let mut statement = connection.prepare(
            "SELECT r.goal_id, r.revision, r.title, r.intent, r.constraints_json, r.author,
                    r.created_at, g.title, g.intent, g.constraints_json
             FROM goal_revisions r
             JOIN goals g ON g.project_id = r.project_id AND g.id = r.goal_id
             WHERE r.project_id = ?1 AND r.status = 'proposed'
             ORDER BY r.created_at DESC, r.id DESC
             LIMIT ?2",
        )?;
        let rows = statement.query_map(params![project_id, limit], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, String>(9)?,
            ))
        })?;
        let mut changes = Vec::new();
        for row in rows {
            let (
                goal_id,
                revision,
                title,
                intent,
                constraints_json,
                author,
                created_at,
                live_title,
                live_intent,
                live_constraints_json,
            ) = row?;
            let before = goal_snapshot_text(&live_title, &live_intent, &live_constraints_json);
            let after = goal_snapshot_text(&title, &intent, &constraints_json);
            let (_, _, diff_text) = line_diff(&before, &after);
            changes.push(SourceControlArtifactChange {
                id: format!("goalproposal:{goal_id}:{revision}"),
                project_id: project_id.to_string(),
                kind: "goal".to_owned(),
                artifact_id: goal_id,
                title: format!("Goal · {title}"),
                change_kind: "modified".to_owned(),
                subtitle: format!("revision {revision} · awaiting approval in GOAL.md inspector"),
                diff_text,
                source: if author.trim().is_empty() {
                    "agent".to_owned()
                } else {
                    author.trim().to_owned()
                },
                reviewed_at: None,
                created_at,
            });
        }
        Ok(changes)
    }

    /// Returns every revision of one goal in ascending revision order.
    pub fn goal_revisions(&self, root: &Path, goal_id: &str) -> Result<Vec<GoalRevision>> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let mut statement = connection.prepare(
            "SELECT id, goal_id, revision, title, intent, constraints_json, status, author,
                    note, created_at
             FROM goal_revisions WHERE project_id = ?1 AND goal_id = ?2
             ORDER BY revision ASC",
        )?;
        let rows = statement.query_map(params![project_id, goal_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, String>(9)?,
            ))
        })?;
        let mut revisions = Vec::new();
        for row in rows {
            let (
                id,
                goal_id,
                revision,
                title,
                intent,
                constraints,
                status,
                author,
                note,
                created_at,
            ) = row?;
            revisions.push(GoalRevision {
                id,
                goal_id,
                revision,
                title,
                intent,
                constraints: parse_string_list(&constraints),
                status,
                author,
                note,
                created_at,
            });
        }
        Ok(revisions)
    }

    /// Deletes one goal and updates `.agents/goals/GOAL.md` before the cache row.
    pub fn delete_goal(&self, root: &Path, goal_id: &str) -> Result<bool> {
        let project_root = PathBuf::from(canonical_root(root)?);
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, root)?;
        let exists: Option<i64> = tx
            .query_row(
                "SELECT 1 FROM goals WHERE project_id = ?1 AND id = ?2",
                params![project_id, goal_id],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Ok(false);
        }
        let before_goal = artifact_snapshot(&tx, project_id, "goal", goal_id)?;
        let state = Self::load_goal_state(&tx, project_id)?;
        let active = state.active_goal_id.as_deref() == Some(goal_id);
        let mut active_after = state.active_goal_id.clone();
        let now = Utc::now().to_rfc3339();
        if active {
            let next: Option<String> = tx
                .query_row(
                    "SELECT id FROM goals WHERE project_id = ?1 AND id <> ?2
                     ORDER BY created_at DESC, id DESC LIMIT 1",
                    params![project_id, goal_id],
                    |row| row.get(0),
                )
                .optional()?;
            let next_goal = match next.as_deref() {
                Some(id) => Self::load_goal(&tx, project_id, id)?,
                None => None,
            };
            write_goal_file(&project_root, next_goal.as_ref(), true)?;
            active_after = next;
        }
        Self::delete_goal_records(&tx, project_id, goal_id)?;
        if active {
            let next_state = GoalState {
                active_goal_id: active_after,
                active_skill_id: state.active_skill_id,
                active_strategy_id: state.active_strategy_id,
            };
            Self::write_goal_state(&tx, project_id, &next_state, &now)?;
        }
        if let Some((title, before_text)) = before_goal {
            record_artifact_change_in(
                &tx,
                project_id,
                "goal",
                goal_id,
                &title,
                "removed",
                Some(&before_text),
                None,
                "user",
            )?;
        }
        tx.commit()?;
        Ok(true)
    }
}
