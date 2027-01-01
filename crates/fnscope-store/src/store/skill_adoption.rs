use std::fs;
use std::path::{Path, PathBuf};

use crate::*;
use anyhow::Result;
use chrono::Utc;
use fnscope_model::{is_builtin_skill_id, skill_folder_slug};
use rusqlite::params;

impl Store {
    /// Imports hand-authored `.agents/skills/<slug>/SKILL.md` files into the project cache.
    pub fn adopt_skill_files(&self, root: &Path) -> Result<Vec<SkillRecord>> {
        self.reconcile_skill_files(root)
    }

    /// Aligns the custom-skill cache with `.agents/skills/<slug>/SKILL.md` on disk.
    ///
    /// Disk edits update cached fields, new folders are adopted, and folders
    /// deleted on disk are pruned from SQLite (resetting the active skill pointer).
    pub fn reconcile_skill_files(&self, root: &Path) -> Result<Vec<SkillRecord>> {
        let canonical = canonical_root(root)?;
        let root_path = Path::new(&canonical);
        let skills_root = root_path.join(".agents").join("skills");
        let mut disk: Vec<(String, String, String, String, bool)> = Vec::new();
        if let Ok(entries) = fs::read_dir(&skills_root) {
            let mut directories: Vec<PathBuf> = entries
                .filter_map(|entry| entry.ok().map(|item| item.path()))
                .filter(|path| path.is_dir())
                .collect();
            directories.sort();
            for directory in directories {
                let Some(folder) = directory.file_name().and_then(|name| name.to_str()) else {
                    continue;
                };
                if folder.starts_with('.')
                    || is_builtin_skill_id(folder)
                    || folder.starts_with("fnscope-")
                {
                    continue;
                }
                let Ok(text) = fs::read_to_string(directory.join("SKILL.md")) else {
                    continue;
                };
                let Some((name, description, instructions)) = parse_skill_markdown(&text, folder)
                else {
                    continue;
                };
                let archived = directory.join(ARCHIVED_SKILL_MARKER).is_file();
                disk.push((folder.to_owned(), name, description, instructions, archived));
            }
        }

        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, root)?;
        let existing_rows: Vec<(String, String, String, String, i64, String, String)> = {
            let mut statement = tx.prepare(
                "SELECT id, name, description, instructions, archived, created_at, updated_at
                 FROM skills WHERE project_id = ?1 ORDER BY created_at ASC, id ASC",
            )?;
            let rows = statement.query_map([project_id], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                ))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut rows: Vec<SkillRecord> = existing_rows
            .into_iter()
            .map(
                |(id, name, description, instructions, archived, created_at, updated_at)| {
                    SkillRecord {
                        id,
                        name,
                        description,
                        instructions,
                        builtin: false,
                        archived: archived != 0,
                        created_at,
                        updated_at,
                    }
                },
            )
            .collect();
        let mut matched = vec![false; rows.len()];
        let now = Utc::now().to_rfc3339();
        let mut adopted = Vec::new();

        for (folder, name, description, instructions, archived) in disk {
            let found = rows.iter().position(|skill| {
                let candidate = SkillRecord {
                    id: skill.id.clone(),
                    name: skill.name.clone(),
                    builtin: false,
                    ..SkillRecord::default()
                };
                skill_folder_slug(&candidate) == folder
                    || skill.name.trim() == folder
                    || skill.name.eq_ignore_ascii_case(&name)
            });
            match found {
                Some(index) => {
                    if matched[index] {
                        continue;
                    }
                    matched[index] = true;
                    let skill = &mut rows[index];
                    let slug = skill_folder_slug(&SkillRecord {
                        id: skill.id.clone(),
                        name: skill.name.clone(),
                        builtin: false,
                        ..SkillRecord::default()
                    });
                    let name_matches = skill.name == name
                        || name == slug
                        || skill.name.eq_ignore_ascii_case(&name);
                    let description_matches = skill.description == description
                        || (skill.description.is_empty() && description == skill.name);
                    if !name_matches
                        || !description_matches
                        || skill.instructions != instructions
                        || skill.archived != archived
                    {
                        if !name_matches {
                            skill.name = name.clone();
                        }
                        if !description_matches {
                            skill.description = description.clone();
                        }
                        skill.instructions = instructions.clone();
                        skill.archived = archived;
                        skill.updated_at = now.clone();
                        tx.execute(
                            "UPDATE skills SET name = ?1, description = ?2, instructions = ?3,
                                              archived = ?4, updated_at = ?5
                             WHERE project_id = ?6 AND id = ?7",
                            params![
                                skill.name,
                                skill.description,
                                skill.instructions,
                                if skill.archived { 1 } else { 0 },
                                now,
                                project_id,
                                skill.id
                            ],
                        )?;
                    }
                }
                None => {
                    let taken = rows.iter().any(|skill| {
                        skill.name.eq_ignore_ascii_case(&name)
                            || skill_folder_slug(&SkillRecord {
                                id: skill.id.clone(),
                                name: skill.name.clone(),
                                builtin: false,
                                ..SkillRecord::default()
                            }) == folder
                    });
                    if taken {
                        continue;
                    }
                    let id = new_assistant_id("skill");
                    tx.execute(
                        "INSERT INTO skills
                         (project_id, id, name, description, instructions, archived,
                          created_at, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
                        params![
                            project_id,
                            id,
                            name,
                            description,
                            instructions,
                            if archived { 1 } else { 0 },
                            now
                        ],
                    )?;
                    let skill = SkillRecord {
                        id,
                        name,
                        description,
                        instructions,
                        builtin: false,
                        archived,
                        created_at: now.clone(),
                        updated_at: now.clone(),
                    };
                    rows.push(skill.clone());
                    matched.push(true);
                    adopted.push(skill);
                }
            }
        }

        for (index, skill) in rows.iter().enumerate() {
            if matched[index] {
                continue;
            }
            tx.execute(
                "DELETE FROM skills WHERE project_id = ?1 AND id = ?2",
                params![project_id, skill.id],
            )?;
        }
        let retained: Vec<SkillRecord> = rows
            .into_iter()
            .enumerate()
            .filter_map(|(index, skill)| matched[index].then_some(skill))
            .collect();
        let state = Self::load_goal_state(&tx, project_id)?;
        let global_active =
            super::global_skills::global_skill_exists_in(&tx, &state.active_skill_id)?;
        if state.active_skill_id != DEFAULT_SKILL_ID
            && !global_active
            && !retained
                .iter()
                .any(|skill| skill.id == state.active_skill_id && !skill.archived)
        {
            let next_state = GoalState {
                active_goal_id: state.active_goal_id,
                active_skill_id: DEFAULT_SKILL_ID.to_owned(),
                active_strategy_id: state.active_strategy_id,
            };
            Self::write_goal_state(&tx, project_id, &next_state, &now)?;
        }
        tx.commit()?;
        let _ = adopted;
        Ok(retained)
    }
}
