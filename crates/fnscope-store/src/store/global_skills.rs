//! User-global skills stored beside the per-user SQLite database.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{bail, Result};
use chrono::Utc;
use fnscope_model::{is_builtin_skill_id, skill_folder_slug, SkillRecord};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

pub(crate) use super::global_skills_reconcile::{
    find_global_skill_in, global_rows_raw, global_skill_exists_in, global_skill_provenance_in,
    global_skill_rows_in, remove_global_skill_folder, write_global_skill_file,
};
use crate::*;

/// One resolved skill with its source and the sources it shadows.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EffectiveSkill {
    /// Resolved skill fields.
    #[serde(flatten)]
    pub skill: SkillRecord,
    /// `builtin`, `global` or `project`.
    pub source: String,
    /// Lower-priority sources hidden by this winning entry.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shadows: Vec<String>,
    /// Originating project root for promoted global skills.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_project_root: Option<String>,
    /// Originating project skill id for promoted global skills.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_skill_id: Option<String>,
}

/// One project-vs-global skill conflict resolved by precedence.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillConflict {
    /// Folder slug both skills resolve to.
    pub slug: String,
    /// Winning source (`project`).
    pub winner_source: String,
    /// Winning skill id.
    pub winner_id: String,
    /// Losing source (`global`).
    pub shadowed_source: String,
    /// Losing skill id.
    pub shadowed_id: String,
}

/// Merged skill view for one project with provenance and conflicts.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EffectiveSkills {
    /// Winning skills in builtin, global, project order.
    pub skills: Vec<EffectiveSkill>,
    /// Project skills shadowing same-slug global skills.
    pub conflicts: Vec<SkillConflict>,
}

impl Store {
    /// User-global skill directory beside the per-user store file.
    pub fn global_skills_dir(&self) -> PathBuf {
        self.path()
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .join("skills")
    }

    /// Lists global skills after reconciling disk edits.
    pub fn list_global_skills(&self) -> Result<Vec<SkillRecord>> {
        let _ = self.reconcile_global_skill_files()?;
        let connection = self.lock();
        Ok(global_skill_rows_in(&connection)?
            .into_iter()
            .map(|(skill, _, _)| skill)
            .collect())
    }

    /// Resolves a global skill by id or folder slug.
    pub fn get_global_skill(&self, reference: &str) -> Result<Option<SkillRecord>> {
        let _ = self.reconcile_global_skill_files()?;
        let connection = self.lock();
        find_global_skill_in(&connection, reference)
    }

    /// Creates one global skill and writes its user-global folder.
    pub fn create_global_skill(
        &self,
        name: &str,
        description: &str,
        instructions: &str,
    ) -> Result<SkillRecord> {
        let name = name.trim();
        let instructions = instructions.trim();
        if name.is_empty() || instructions.is_empty() {
            bail!("global skill name and instructions are required");
        }
        let _ = self.reconcile_global_skill_files()?;
        let candidate = SkillRecord {
            name: name.to_owned(),
            builtin: false,
            ..SkillRecord::default()
        };
        let slug = skill_folder_slug(&candidate);
        if is_builtin_skill_id(&slug) || slug.starts_with("fnscope-") {
            bail!("global skill name conflicts with a built-in skill folder `{slug}`");
        }
        if is_builtin_skill_id(name) {
            bail!("global skill name conflicts with a built-in skill");
        }
        let now = Utc::now().to_rfc3339();
        let id = new_assistant_id("gskill");
        let skill = SkillRecord {
            id: id.clone(),
            name: name.to_owned(),
            description: description.trim().to_owned(),
            instructions: instructions.to_owned(),
            builtin: false,
            archived: false,
            created_at: now.clone(),
            updated_at: now,
        };
        let dir = self.global_skills_dir();
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        for (existing_id, existing_name) in global_rows_raw(&tx)? {
            if existing_name.eq_ignore_ascii_case(name) {
                bail!("a global skill named `{name}` already exists");
            }
            let existing = SkillRecord {
                id: existing_id,
                name: existing_name,
                builtin: false,
                ..SkillRecord::default()
            };
            if skill_folder_slug(&existing) == slug {
                bail!("a global skill with the same folder name `{slug}` already exists");
            }
        }
        write_global_skill_file(&dir, &skill)?;
        tx.execute(
            "INSERT INTO global_skills
             (id, name, description, instructions, source_project_root, source_skill_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, '', '', ?5, ?5)",
            params![id, name, description.trim(), instructions, skill.created_at],
        )?;
        tx.commit()?;
        Ok(skill)
    }

    /// Updates one global skill; built-ins remain immutable and read-only.
    pub fn update_global_skill(
        &self,
        skill_id: &str,
        name: &str,
        description: &str,
        instructions: &str,
    ) -> Result<Option<SkillRecord>> {
        if is_builtin_skill_id(skill_id) {
            bail!("skill `{skill_id}` is built-in and read-only; it cannot be edited");
        }
        let name = name.trim();
        let instructions = instructions.trim();
        if name.is_empty() || instructions.is_empty() {
            bail!("global skill name and instructions are required");
        }
        let _ = self.reconcile_global_skill_files()?;
        let candidate = SkillRecord {
            id: skill_id.to_owned(),
            name: name.to_owned(),
            builtin: false,
            ..SkillRecord::default()
        };
        let slug = skill_folder_slug(&candidate);
        if is_builtin_skill_id(&slug) || slug.starts_with("fnscope-") {
            bail!("global skill name conflicts with a built-in skill folder `{slug}`");
        }
        let now = Utc::now().to_rfc3339();
        let dir = self.global_skills_dir();
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let current: Option<(String, String, String, String)> = tx
            .query_row(
                "SELECT name, description, instructions, created_at FROM global_skills WHERE id = ?1",
                params![skill_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        let Some((previous_name, _old_description, _old_instructions, created_at)) = current else {
            return Ok(None);
        };
        for (existing_id, existing_name) in global_rows_raw(&tx)? {
            if existing_id == skill_id {
                continue;
            }
            if existing_name.eq_ignore_ascii_case(name) {
                bail!("a global skill named `{name}` already exists");
            }
            let existing = SkillRecord {
                id: existing_id,
                name: existing_name,
                builtin: false,
                ..SkillRecord::default()
            };
            if skill_folder_slug(&existing) == slug {
                bail!("a global skill with the same folder name `{slug}` already exists");
            }
        }
        let skill = SkillRecord {
            id: skill_id.to_owned(),
            name: name.to_owned(),
            description: description.trim().to_owned(),
            instructions: instructions.to_owned(),
            builtin: false,
            archived: false,
            created_at,
            updated_at: now.clone(),
        };
        write_global_skill_file(&dir, &skill)?;
        tx.execute(
            "UPDATE global_skills
             SET name = ?1, description = ?2, instructions = ?3, updated_at = ?4
             WHERE id = ?5",
            params![name, description.trim(), instructions, now, skill_id],
        )?;
        tx.commit()?;
        let previous = SkillRecord {
            id: skill_id.to_owned(),
            name: previous_name,
            builtin: false,
            ..SkillRecord::default()
        };
        let previous_slug = skill_folder_slug(&previous);
        if previous_slug != slug {
            remove_global_skill_folder(&dir, &previous_slug);
        }
        Ok(Some(skill))
    }

    /// Deletes one global skill and its user-global folder.
    pub fn delete_global_skill(&self, skill_id: &str) -> Result<bool> {
        if is_builtin_skill_id(skill_id) {
            bail!("skill `{skill_id}` is built-in and read-only; it cannot be deleted");
        }
        let _ = self.reconcile_global_skill_files()?;
        let dir = self.global_skills_dir();
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let name: Option<String> = tx
            .query_row(
                "SELECT name FROM global_skills WHERE id = ?1",
                params![skill_id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(name) = name else {
            return Ok(false);
        };
        let skill = SkillRecord {
            id: skill_id.to_owned(),
            name,
            builtin: false,
            ..SkillRecord::default()
        };
        remove_global_skill_folder(&dir, &skill_folder_slug(&skill));
        let deleted = tx.execute("DELETE FROM global_skills WHERE id = ?1", params![skill_id])?;
        tx.commit()?;
        Ok(deleted > 0)
    }
}
