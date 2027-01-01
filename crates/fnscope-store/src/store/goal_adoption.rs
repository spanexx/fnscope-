use std::fs;
use std::path::Path;

use crate::*;
use anyhow::Result;
use chrono::Utc;
use rusqlite::params;

impl Store {
    /// Imports or aligns `.agents/goals/GOAL.md` so disk content is the goal truth.
    ///
    /// Existing active goals take disk edits as a new approved user revision;
    /// a missing file removes the active goal cache and never gets recreated on read.
    pub fn adopt_goal_file(&self, root: &Path) -> Result<Option<GoalRecord>> {
        self.reconcile_goal_file(root)
    }

    /// Reconciles the active goal cache with the canonical goal file on disk.
    pub fn reconcile_goal_file(&self, root: &Path) -> Result<Option<GoalRecord>> {
        let canonical = canonical_root(root)?;
        let canonical_path = Path::new(&canonical);
        let path = canonical_path.join(GOAL_FILE_PATH);
        let exists = path.exists();
        let parsed = if exists {
            read_goal_file(canonical_path)?
        } else {
            None
        };

        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, canonical_path)?;
        let state = Self::load_goal_state(&tx, project_id)?;
        let active = match state.active_goal_id.as_deref() {
            Some(id) => Self::load_goal(&tx, project_id, id)?,
            None => None,
        };
        let now = Utc::now().to_rfc3339();

        let result = match parsed {
            Some((title, intent, constraints)) => {
                let constraints_json = serde_json::to_string(&constraints)?;
                match active {
                    Some(existing)
                        if existing.title == title
                            && goal_intent_body(&existing.intent, &existing.title) == intent
                            && existing.constraints == constraints =>
                    {
                        Some(existing)
                    }
                    Some(existing) => {
                        let next_revision: i64 = tx.query_row(
                            "SELECT COALESCE(MAX(revision), 0) + 1 FROM goal_revisions
                             WHERE project_id = ?1 AND goal_id = ?2",
                            params![project_id, existing.id],
                            |row| row.get(0),
                        )?;
                        tx.execute(
                            "UPDATE goals SET title = ?1, intent = ?2, constraints_json = ?3,
                                              revision = ?4, updated_at = ?5
                             WHERE project_id = ?6 AND id = ?7",
                            params![
                                title,
                                intent,
                                constraints_json,
                                next_revision,
                                now,
                                project_id,
                                existing.id
                            ],
                        )?;
                        tx.execute(
                            "INSERT INTO goal_revisions
                             (project_id, id, goal_id, revision, title, intent, constraints_json,
                              status, author, note, created_at)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'approved', 'user', ?8, ?9)",
                            params![
                                project_id,
                                new_assistant_id("rev"),
                                existing.id,
                                next_revision,
                                title,
                                intent,
                                constraints_json,
                                "adopted from .agents/goals/GOAL.md",
                                now,
                            ],
                        )?;
                        Some(GoalRecord {
                            id: existing.id,
                            title,
                            intent,
                            constraints,
                            revision: next_revision,
                            created_at: existing.created_at,
                            updated_at: now.clone(),
                        })
                    }
                    None => {
                        let id = new_assistant_id("goal");
                        tx.execute(
                            "INSERT INTO goals
                             (project_id, id, title, intent, constraints_json, revision,
                              created_at, updated_at)
                             VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6, ?6)",
                            params![project_id, id, title, intent, constraints_json, now],
                        )?;
                        tx.execute(
                            "INSERT INTO goal_revisions
                             (project_id, id, goal_id, revision, title, intent, constraints_json,
                              status, author, note, created_at)
                             VALUES (?1, ?2, ?3, 1, ?4, ?5, ?6, 'approved', 'user', ?7, ?8)",
                            params![
                                project_id,
                                new_assistant_id("rev"),
                                id,
                                title,
                                intent,
                                constraints_json,
                                "adopted from .agents/goals/GOAL.md",
                                now,
                            ],
                        )?;
                        let mut next_state = state.clone();
                        next_state.active_goal_id = Some(id.clone());
                        Self::write_goal_state(&tx, project_id, &next_state, &now)?;
                        Some(GoalRecord {
                            id,
                            title,
                            intent,
                            constraints,
                            revision: 1,
                            created_at: now.clone(),
                            updated_at: now.clone(),
                        })
                    }
                }
            }
            None if !exists => match active {
                Some(existing) => {
                    Self::delete_goal_records(&tx, project_id, &existing.id)?;
                    let mut next_state = state.clone();
                    next_state.active_goal_id = None;
                    Self::write_goal_state(&tx, project_id, &next_state, &now)?;
                    None
                }
                None => None,
            },
            None => active,
        };
        tx.commit()?;
        Ok(result)
    }
}
