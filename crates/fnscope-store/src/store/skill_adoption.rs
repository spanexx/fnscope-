use std::fs;
use std::path::{Path, PathBuf};

use crate::*;
use anyhow::Result;
use chrono::Utc;
use rusqlite::params;

impl Store {
    /// Imports hand-authored `.agents/skills/<slug>/SKILL.md` files into a project.
    ///
    /// Builtin slugs and already stored names/folders are skipped, and existing
    /// files are left untouched so fnscope can list them without rewriting them.
    pub fn adopt_skill_files(&self, root: &Path) -> Result<Vec<SkillRecord>> {
        let canonical = canonical_root(root)?;
        let skills_root = Path::new(&canonical).join(".agents").join("skills");
        let Ok(entries) = fs::read_dir(&skills_root) else {
            return Ok(Vec::new());
        };
        let mut directories: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok().map(|item| item.path()))
            .filter(|path| path.is_dir())
            .collect();
        directories.sort();
        if directories.is_empty() {
            return Ok(Vec::new());
        }

        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, Path::new(&canonical))?;
        let mut existing: Vec<(String, String)> = {
            let mut statement =
                connection.prepare("SELECT id, name FROM skills WHERE project_id = ?1")?;
            let rows = statement.query_map([project_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut adopted = Vec::new();
        for directory in directories {
            let Some(folder) = directory
                .file_name()
                .and_then(|name| name.to_str())
                .map(str::to_owned)
            else {
                continue;
            };
            if folder.starts_with('.')
                || fnscope_model::is_builtin_skill_id(&folder)
                || folder.starts_with("fnscope-")
            {
                continue;
            }
            let path = directory.join("SKILL.md");
            if file_is_ignored(&directory, "SKILL.md") {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            let Some((name, description, instructions)) = parse_skill_markdown(&text, &folder)
            else {
                continue;
            };
            let taken = existing.iter().any(|(id, existing_name)| {
                existing_name.eq_ignore_ascii_case(&name)
                    || skill_folder_slug(&SkillRecord {
                        id: id.clone(),
                        name: existing_name.clone(),
                        builtin: false,
                        ..SkillRecord::default()
                    }) == folder
            });
            if taken {
                continue;
            }
            let id = new_assistant_id("skill");
            let now = Utc::now().to_rfc3339();
            connection.execute(
                "INSERT INTO skills
                 (project_id, id, name, description, instructions, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
                params![project_id, id, name, description, instructions, now],
            )?;
            existing.push((id.clone(), name.clone()));
            adopted.push(SkillRecord {
                id,
                name,
                description,
                instructions,
                builtin: false,
                created_at: now.clone(),
                updated_at: now,
            });
        }
        Ok(adopted)
    }
}
