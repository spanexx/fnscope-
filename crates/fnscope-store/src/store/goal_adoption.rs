use std::fs;
use std::path::Path;

use crate::*;
use anyhow::Result;
use chrono::Utc;
use rusqlite::params;

impl Store {
    /// Imports an existing `.agents/goals/GOAL.md` into a project that has no stored goals yet.
    ///
    /// The file stays on disk untouched; the imported goal becomes active with
    /// an approved revision whose note records the disk origin.
    pub fn adopt_goal_file(&self, root: &Path) -> Result<Option<GoalRecord>> {
        let canonical = canonical_root(root)?;
        let path = Path::new(&canonical).join(GOAL_FILE_PATH);
        if path
            .parent()
            .is_some_and(|parent| file_is_ignored(parent, "GOAL.md"))
        {
            return Ok(None);
        }
        let Ok(text) = fs::read_to_string(&path) else {
            return Ok(None);
        };
        if text.trim().is_empty() {
            return Ok(None);
        }
        let Some((title, intent, constraints)) = parse_goal_file_markdown(&text) else {
            return Ok(None);
        };
        let constraints = normalize_string_list(constraints);
        let constraints_json = serde_json::to_string(&constraints)?;
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, Path::new(&canonical))?;
        let existing: i64 = tx.query_row(
            "SELECT COUNT(*) FROM goals WHERE project_id = ?1",
            [project_id],
            |row| row.get(0),
        )?;
        if existing > 0 {
            return Ok(None);
        }
        let now = Utc::now().to_rfc3339();
        let id = new_assistant_id("goal");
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
                "adopted from .agents/goals/GOAL.md",
                now,
            ],
        )?;
        let mut state = Self::load_goal_state(&tx, project_id)?;
        if state.active_goal_id.is_none() {
            state.active_goal_id = Some(id.clone());
        }
        Self::write_goal_state(&tx, project_id, &state, &now)?;
        tx.commit()?;
        Ok(Some(GoalRecord {
            id,
            title,
            intent,
            constraints,
            revision: 1,
            created_at: now.clone(),
            updated_at: now,
        }))
    }
}
