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
    /// Lists every goal in creation order after aligning the active goal with disk.
    pub fn list_goals(&self, root: &Path) -> Result<Vec<GoalRecord>> {
        let _ = self.reconcile_goal_file(root)?;
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let mut statement = connection.prepare(
            "SELECT id, title, intent, constraints_json, revision, created_at, updated_at
             FROM goals WHERE project_id = ?1 ORDER BY created_at ASC, id ASC",
        )?;
        let rows = statement.query_map([project_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
            ))
        })?;
        let mut goals = Vec::new();
        for row in rows {
            let (id, title, intent, constraints, revision, created_at, updated_at) = row?;
            goals.push(GoalRecord {
                id,
                title,
                intent,
                constraints: parse_string_list(&constraints),
                revision,
                created_at,
                updated_at,
            });
        }
        drop(statement);
        drop(connection);
        Ok(goals)
    }

    /// Reads one goal by id after disk reconciliation.
    pub fn get_goal(&self, root: &Path, goal_id: &str) -> Result<Option<GoalRecord>> {
        let _ = self.reconcile_goal_file(root)?;
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        Self::load_goal(&connection, project_id, goal_id)
    }

    /// Imports a user-owned goal, records revision 1 and activates it when none is active.
    pub fn create_goal(
        &self,
        root: &Path,
        title: &str,
        intent: &str,
        constraints: Vec<String>,
        note: &str,
    ) -> Result<GoalRecord> {
        let title = title.trim();
        let intent = intent.trim();
        if title.is_empty() || intent.is_empty() {
            bail!("goal title and intent are required");
        }
        let _ = self.reconcile_goal_file(root)?;
        let constraints = normalize_string_list(constraints);
        let constraints_json = serde_json::to_string(&constraints)?;
        let project_root = PathBuf::from(canonical_root(root)?);
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, root)?;
        let now = Utc::now().to_rfc3339();
        let id = new_assistant_id("goal");
        let record = GoalRecord {
            id: id.clone(),
            title: title.to_owned(),
            intent: intent.to_owned(),
            constraints: constraints.clone(),
            revision: 1,
            created_at: now.clone(),
            updated_at: now.clone(),
        };
        let mut state = Self::load_goal_state(&tx, project_id)?;
        let activated = state.active_goal_id.is_none();
        if activated {
            write_goal_file(&project_root, Some(&record), true)?;
        }
        let before_goal = artifact_snapshot(&tx, project_id, "goal", &id)?;
        tx.execute(
            "INSERT INTO goals
             (project_id, id, title, intent, constraints_json, revision, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6, ?6)",
            params![project_id, id, title, intent, constraints_json, now],
        )?;
        tx.execute(
            "INSERT INTO goal_revisions
             (project_id, id, goal_id, revision, title, intent, constraints_json, status, author,
              note, created_at)
             VALUES (?1, ?2, ?3, 1, ?4, ?5, ?6, 'approved', 'user', ?7, ?8)",
            params![
                project_id,
                new_assistant_id("rev"),
                id,
                title,
                intent,
                constraints_json,
                note.trim(),
                now,
            ],
        )?;
        if activated {
            state.active_goal_id = Some(id.clone());
        }
        Self::write_goal_state(&tx, project_id, &state, &now)?;
        if let Some((title_text, after_text)) = artifact_snapshot(&tx, project_id, "goal", &id)? {
            let before_text = before_goal.as_ref().map(|(_, text)| text.as_str());
            record_artifact_change_in(
                &tx,
                project_id,
                "goal",
                &id,
                &title_text,
                "added",
                before_text,
                Some(&after_text),
                "user",
            )?;
        }
        tx.commit()?;
        Ok(record)
    }

    /// Applies a user edit as a new approved revision.
    pub fn update_goal(
        &self,
        root: &Path,
        goal_id: &str,
        title: &str,
        intent: &str,
        constraints: Vec<String>,
        author: &str,
        note: &str,
    ) -> Result<Option<GoalRecord>> {
        let title = title.trim();
        let intent = intent.trim();
        if title.is_empty() || intent.is_empty() {
            bail!("goal title and intent are required");
        }
        let _ = self.reconcile_goal_file(root)?;
        let constraints = normalize_string_list(constraints);
        let constraints_json = serde_json::to_string(&constraints)?;
        let project_root = PathBuf::from(canonical_root(root)?);
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, root)?;
        let Some(existing) = Self::load_goal(&tx, project_id, goal_id)? else {
            return Ok(None);
        };
        let before_goal = artifact_snapshot(&tx, project_id, "goal", goal_id)?;
        let now = Utc::now().to_rfc3339();
        let next_revision: i64 = tx.query_row(
            "SELECT COALESCE(MAX(revision), 0) + 1 FROM goal_revisions
             WHERE project_id = ?1 AND goal_id = ?2",
            params![project_id, goal_id],
            |row| row.get(0),
        )?;
        let updated = GoalRecord {
            id: existing.id,
            title: title.to_owned(),
            intent: intent.to_owned(),
            constraints,
            revision: next_revision,
            created_at: existing.created_at,
            updated_at: now.clone(),
        };
        let active = Self::load_goal_state(&tx, project_id)?
            .active_goal_id
            .as_deref()
            == Some(goal_id);
        if active {
            write_goal_file(&project_root, Some(&updated), true)?;
        }
        tx.execute(
            "UPDATE goals SET title = ?1, intent = ?2, constraints_json = ?3, revision = ?4,
                              updated_at = ?5
             WHERE project_id = ?6 AND id = ?7",
            params![
                title,
                intent,
                constraints_json,
                next_revision,
                now,
                project_id,
                goal_id
            ],
        )?;
        tx.execute(
            "INSERT INTO goal_revisions
             (project_id, id, goal_id, revision, title, intent, constraints_json, status, author,
              note, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'approved', ?8, ?9, ?10)",
            params![
                project_id,
                new_assistant_id("rev"),
                goal_id,
                next_revision,
                title,
                intent,
                constraints_json,
                author.trim(),
                note.trim(),
                now,
            ],
        )?;
        if let Some((title_text, after_text)) = artifact_snapshot(&tx, project_id, "goal", goal_id)?
        {
            let before_text = before_goal.as_ref().map(|(_, text)| text.as_str());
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
                author.trim(),
            )?;
        }
        tx.commit()?;
        Ok(Some(updated))
    }

    /// Appends an agent-proposed edit; the live goal stays unchanged until approved.
    pub fn propose_goal_edit(
        &self,
        root: &Path,
        goal_id: &str,
        title: Option<&str>,
        intent: Option<&str>,
        constraints: Option<Vec<String>>,
        note: &str,
    ) -> Result<Option<GoalRevision>> {
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, root)?;
        let Some(existing) = Self::load_goal(&tx, project_id, goal_id)? else {
            return Ok(None);
        };
        let title = title.unwrap_or(&existing.title).trim().to_owned();
        let intent = intent.unwrap_or(&existing.intent).trim().to_owned();
        if title.is_empty() || intent.is_empty() {
            bail!("goal title and intent are required");
        }
        let constraints = constraints
            .map(normalize_string_list)
            .unwrap_or_else(|| existing.constraints.clone());
        let constraints_json = serde_json::to_string(&constraints)?;
        let now = Utc::now().to_rfc3339();
        let revision: i64 = tx.query_row(
            "SELECT COALESCE(MAX(revision), 0) + 1 FROM goal_revisions
             WHERE project_id = ?1 AND goal_id = ?2",
            params![project_id, goal_id],
            |row| row.get(0),
        )?;
        let id = new_assistant_id("rev");
        tx.execute(
            "INSERT INTO goal_revisions
             (project_id, id, goal_id, revision, title, intent, constraints_json, status, author,
              note, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'proposed', 'agent', ?8, ?9)",
            params![
                project_id,
                id,
                goal_id,
                revision,
                title,
                intent,
                constraints_json,
                note.trim(),
                now,
            ],
        )?;
        tx.commit()?;
        Ok(Some(GoalRevision {
            id,
            goal_id: goal_id.to_owned(),
            revision,
            title,
            intent,
            constraints,
            status: "proposed".to_owned(),
            author: "agent".to_owned(),
            note: note.trim().to_owned(),
            created_at: now,
        }))
    }

    /// Approves a proposed revision and makes it the current goal.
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
        let proposal: Option<(String, String, String, String)> = tx
            .query_row(
                "SELECT title, intent, constraints_json, status FROM goal_revisions
                 WHERE project_id = ?1 AND goal_id = ?2 AND revision = ?3 AND status = 'proposed'",
                params![project_id, goal_id, revision],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        let Some((title, intent, constraints_json, _)) = proposal else {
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
        tx.commit()?;
        Ok(Some(approved))
    }

    /// Rejects a proposed revision; the goal stays unchanged.
    pub fn reject_goal_edit(
        &self,
        root: &Path,
        goal_id: &str,
        revision: i64,
    ) -> Result<Option<GoalRevision>> {
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, root)?;
        let row: Option<(String, i64, String, String, String, String, String, String)> = tx
            .query_row(
                "SELECT id, revision, title, intent, constraints_json, status, author, created_at
                 FROM goal_revisions
                 WHERE project_id = ?1 AND goal_id = ?2 AND revision = ?3 AND status = 'proposed'",
                params![project_id, goal_id, revision],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                        row.get(7)?,
                    ))
                },
            )
            .optional()?;
        let Some((id, rev, title, intent, constraints_json, _, author, created_at)) = row else {
            return Ok(None);
        };
        let note: String = tx.query_row(
            "SELECT note FROM goal_revisions
             WHERE project_id = ?1 AND goal_id = ?2 AND revision = ?3",
            params![project_id, goal_id, revision],
            |row| row.get(0),
        )?;
        tx.execute(
            "UPDATE goal_revisions SET status = 'rejected'
             WHERE project_id = ?1 AND goal_id = ?2 AND revision = ?3",
            params![project_id, goal_id, revision],
        )?;
        tx.commit()?;
        Ok(Some(GoalRevision {
            id,
            goal_id: goal_id.to_owned(),
            revision: rev,
            title,
            intent,
            constraints: parse_string_list(&constraints_json),
            status: "rejected".to_owned(),
            author,
            note,
            created_at,
        }))
    }
}
