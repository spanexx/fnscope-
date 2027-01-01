//! Disk reconciliation and shared row probes for user-global skills.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::Utc;
use fnscope_model::{is_builtin_skill_id, skill_folder_slug, SkillRecord};
use rusqlite::{params, Connection, OptionalExtension};

use crate::*;
impl Store {
    pub fn reconcile_global_skill_files(&self) -> Result<Vec<SkillRecord>> {
        let dir = self.global_skills_dir();
        let mut disk: Vec<(String, String, String, String)> = Vec::new();
        if let Ok(entries) = fs::read_dir(&dir) {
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
                disk.push((folder.to_owned(), name, description, instructions));
            }
        }
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let existing: Vec<(
            String,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
        )> = global_rows_full(&tx)?;
        let mut rows: Vec<SkillRecord> = existing
            .iter()
            .map(
                |(id, name, description, instructions, _, _, created_at, updated_at)| SkillRecord {
                    id: id.clone(),
                    name: name.clone(),
                    description: description.clone(),
                    instructions: instructions.clone(),
                    builtin: false,
                    archived: false,
                    created_at: created_at.clone(),
                    updated_at: updated_at.clone(),
                },
            )
            .collect();
        let mut matched = vec![false; rows.len()];
        let now = Utc::now().to_rfc3339();
        for (folder, name, description, instructions) in disk {
            let found = rows.iter().position(|skill| {
                let candidate = SkillRecord {
                    id: skill.id.clone(),
                    name: skill.name.clone(),
                    builtin: false,
                    ..SkillRecord::default()
                };
                skill_folder_slug(&candidate) == folder || skill.name.eq_ignore_ascii_case(&name)
            });
            match found {
                Some(index) => {
                    if matched[index] {
                        continue;
                    }
                    matched[index] = true;
                    let skill = &mut rows[index];
                    let candidate = SkillRecord {
                        id: skill.id.clone(),
                        name: skill.name.clone(),
                        builtin: false,
                        ..SkillRecord::default()
                    };
                    let name_matches = skill.name == name
                        || name == folder
                        || skill_folder_slug(&candidate) == folder;
                    if !name_matches
                        || skill.description != description
                        || skill.instructions != instructions
                    {
                        if !name_matches {
                            skill.name = name.clone();
                        }
                        skill.description = description.clone();
                        skill.instructions = instructions.clone();
                        skill.updated_at = now.clone();
                        tx.execute(
                            "UPDATE global_skills
                             SET name = ?1, description = ?2, instructions = ?3, updated_at = ?4
                             WHERE id = ?5",
                            params![skill.name, description, instructions, now, skill.id],
                        )?;
                    }
                }
                None => {
                    let id = new_assistant_id("gskill");
                    tx.execute(
                        "INSERT INTO global_skills
                         (id, name, description, instructions, source_project_root, source_skill_id, created_at, updated_at)
                         VALUES (?1, ?2, ?3, ?4, '', '', ?5, ?5)",
                        params![id, name, description, instructions, now],
                    )?;
                    rows.push(SkillRecord {
                        id,
                        name,
                        description,
                        instructions,
                        builtin: false,
                        archived: false,
                        created_at: now.clone(),
                        updated_at: now.clone(),
                    });
                    matched.push(true);
                }
            }
        }
        for (index, skill) in rows.iter().enumerate() {
            if !matched[index] {
                tx.execute("DELETE FROM global_skills WHERE id = ?1", params![skill.id])?;
            }
        }
        let retained: Vec<SkillRecord> = rows
            .into_iter()
            .enumerate()
            .filter_map(|(index, skill)| matched[index].then_some(skill))
            .collect();
        tx.commit()?;
        Ok(retained)
    }
}

pub(crate) fn write_global_skill_file(dir: &Path, skill: &SkillRecord) -> Result<()> {
    let directory = dir.join(skill_folder_slug(skill));
    fs::create_dir_all(&directory)
        .with_context(|| format!("creating global skill folder {}", directory.display()))?;
    let body = skill_file_body(skill)?;
    fs::write(directory.join("SKILL.md"), body)
        .with_context(|| format!("writing global skill file in {}", directory.display()))?;
    Ok(())
}

/// Removes one global skill folder by slug.
pub(crate) fn remove_global_skill_folder(dir: &Path, slug: &str) {
    let directory = dir.join(slug);
    if directory.is_dir() {
        let _ = fs::remove_dir_all(directory);
    }
}

pub(crate) fn global_rows_raw(connection: &Connection) -> Result<Vec<(String, String)>> {
    let mut statement =
        connection.prepare("SELECT id, name FROM global_skills ORDER BY created_at ASC, id ASC")?;
    let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub(crate) fn global_rows_full(
    connection: &Connection,
) -> Result<
    Vec<(
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
    )>,
> {
    let mut statement = connection.prepare(
        "SELECT id, name, description, instructions, source_project_root, source_skill_id,
                created_at, updated_at
         FROM global_skills ORDER BY created_at ASC, id ASC",
    )?;
    let rows = statement.query_map([], |row| {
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
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Global skill rows with provenance metadata for effective resolution.
pub(crate) fn global_skill_rows_in(
    connection: &Connection,
) -> Result<Vec<(SkillRecord, String, String)>> {
    Ok(global_rows_full(connection)?
        .into_iter()
        .map(
            |(id, name, description, instructions, root, skill_id, created_at, updated_at)| {
                (
                    SkillRecord {
                        id,
                        name,
                        description,
                        instructions,
                        builtin: false,
                        archived: false,
                        created_at,
                        updated_at,
                    },
                    root,
                    skill_id,
                )
            },
        )
        .collect())
}

/// Resolves a global skill row by exact id or folder/name slug.
pub(crate) fn find_global_skill_in(
    connection: &Connection,
    reference: &str,
) -> Result<Option<SkillRecord>> {
    let reference = reference.trim();
    if reference.is_empty() {
        return Ok(None);
    }
    let rows = global_skill_rows_in(connection)?;
    if let Some((skill, _, _)) = rows.iter().find(|(skill, _, _)| skill.id == reference) {
        return Ok(Some(skill.clone()));
    }
    let candidate = SkillRecord {
        name: reference.to_owned(),
        builtin: false,
        ..SkillRecord::default()
    };
    let slug = skill_folder_slug(&candidate);
    Ok(rows.into_iter().find_map(|(skill, _, _)| {
        let candidate = SkillRecord {
            id: skill.id.clone(),
            name: skill.name.clone(),
            builtin: false,
            ..SkillRecord::default()
        };
        (skill_folder_slug(&candidate) == reference || skill_folder_slug(&candidate) == slug)
            .then_some(skill)
    }))
}

/// True when a global row exists for one exact id or folder slug.
pub(crate) fn global_skill_exists_in(connection: &Connection, reference: &str) -> Result<bool> {
    Ok(find_global_skill_in(connection, reference)?.is_some())
}

/// Returns the stored promotion provenance `(source_project_root, source_skill_id)` for one id.
pub(crate) fn global_skill_provenance_in(
    connection: &Connection,
    skill_id: &str,
) -> Result<Option<(String, String)>> {
    Ok(connection
        .query_row(
            "SELECT source_project_root, source_skill_id FROM global_skills WHERE id = ?1",
            params![skill_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?)
}
