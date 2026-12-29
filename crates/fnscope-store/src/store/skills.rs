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
    /// Lists the builtin skills followed by project custom skills, adopting disk skills first.
    pub fn list_skills(&self, root: &Path) -> Result<Vec<SkillRecord>> {
        let _ = self.adopt_skill_files(root)?;
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let mut skills = builtin_skills();
        let mut statement = connection.prepare(
            "SELECT id, name, description, instructions, created_at, updated_at
             FROM skills WHERE project_id = ?1 ORDER BY created_at ASC, id ASC",
        )?;
        let rows = statement.query_map([project_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
            ))
        })?;
        for row in rows {
            let (id, name, description, instructions, created_at, updated_at) = row?;
            skills.push(SkillRecord {
                id,
                name,
                description,
                instructions,
                builtin: false,
                created_at,
                updated_at,
            });
        }
        sync_skill_files(Path::new(&canonical_root(root)?), &skills)?;
        Ok(skills)
    }

    /// Reads one skill by id, including every code-owned builtin.
    pub fn get_skill(&self, root: &Path, skill_id: &str) -> Result<Option<SkillRecord>> {
        let project_root = PathBuf::from(canonical_root(root)?);
        if let Some(skill) = builtin_skill(skill_id) {
            write_skill_file(&project_root, &skill)?;
            return Ok(Some(skill));
        }
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let row: Option<(String, String, String, String, String, String)> = connection
            .query_row(
                "SELECT id, name, description, instructions, created_at, updated_at
                 FROM skills WHERE project_id = ?1 AND id = ?2",
                params![project_id, skill_id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                },
            )
            .optional()?;
        let skill = row.map(
            |(id, name, description, instructions, created_at, updated_at)| SkillRecord {
                id,
                name,
                description,
                instructions,
                builtin: false,
                created_at,
                updated_at,
            },
        );
        if let Some(skill) = &skill {
            write_skill_file(&project_root, skill)?;
        }
        Ok(skill)
    }

    /// Imports a custom planning skill for one project.
    pub fn create_skill(
        &self,
        root: &Path,
        name: &str,
        description: &str,
        instructions: &str,
    ) -> Result<SkillRecord> {
        let name = name.trim();
        let instructions = instructions.trim();
        if name.is_empty() || instructions.is_empty() {
            bail!("skill name and instructions are required");
        }
        let _ = self.adopt_skill_files(root)?;
        let id = new_assistant_id("skill");
        let now = Utc::now().to_rfc3339();
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let project_id = Self::project_id_in(&transaction, root)?;
        let candidate = SkillRecord {
            id: id.clone(),
            name: name.to_owned(),
            builtin: false,
            ..SkillRecord::default()
        };
        let slug = skill_folder_slug(&candidate);
        if is_builtin_skill_id(&slug) || slug.starts_with("fnscope-") {
            bail!("skill name conflicts with a built-in skill folder `{slug}`");
        }
        let existing = {
            let mut statement =
                transaction.prepare("SELECT id, name FROM skills WHERE project_id = ?1")?;
            let rows = statement.query_map([project_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (existing_id, existing_name) in existing {
            if existing_name.eq_ignore_ascii_case(name) {
                bail!("a skill named `{name}` already exists");
            }
            let existing_skill = SkillRecord {
                id: existing_id,
                name: existing_name,
                builtin: false,
                ..SkillRecord::default()
            };
            if skill_folder_slug(&existing_skill) == slug {
                bail!("a skill with the same folder name `{slug}` already exists");
            }
        }
        transaction.execute(
            "INSERT INTO skills
             (project_id, id, name, description, instructions, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            params![project_id, id, name, description.trim(), instructions, now],
        )?;
        if let Some((title, after_text)) =
            artifact_snapshot(&transaction, project_id, "skill", &id)?
        {
            record_artifact_change_in(
                &transaction,
                project_id,
                "skill",
                &id,
                &title,
                "added",
                None,
                Some(&after_text),
                "user",
            )?;
        }
        transaction.commit()?;
        drop(connection);
        let skill = SkillRecord {
            id,
            name: name.to_owned(),
            description: description.trim().to_owned(),
            instructions: instructions.to_owned(),
            builtin: false,
            created_at: now.clone(),
            updated_at: now,
        };
        write_skill_file_with(Path::new(&canonical_root(root)?), &skill, true)?;
        Ok(skill)
    }

    /// Updates a custom skill; the builtin skill is immutable.
    pub fn update_skill(
        &self,
        root: &Path,
        skill_id: &str,
        name: &str,
        description: &str,
        instructions: &str,
    ) -> Result<Option<SkillRecord>> {
        if skill_id == DEFAULT_SKILL_ID {
            bail!("the builtin skill cannot be edited");
        }
        if is_builtin_skill_id(skill_id) {
            bail!("skill `{skill_id}` is built-in and read-only; it cannot be edited");
        }
        let name = name.trim();
        let instructions = instructions.trim();
        if name.is_empty() || instructions.is_empty() {
            bail!("skill name and instructions are required");
        }
        let now = Utc::now().to_rfc3339();
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let project_id = Self::project_id_in(&transaction, root)?;
        let candidate = SkillRecord {
            id: skill_id.to_owned(),
            name: name.to_owned(),
            builtin: false,
            ..SkillRecord::default()
        };
        let slug = skill_folder_slug(&candidate);
        if is_builtin_skill_id(&slug) || slug.starts_with("fnscope-") {
            bail!("skill name conflicts with a built-in skill folder `{slug}`");
        }
        let existing = {
            let mut statement = transaction
                .prepare("SELECT id, name FROM skills WHERE project_id = ?1 AND id <> ?2")?;
            let rows = statement.query_map(params![project_id, skill_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (existing_id, existing_name) in existing {
            if existing_name.eq_ignore_ascii_case(name) {
                bail!("a skill named `{name}` already exists");
            }
            let existing_skill = SkillRecord {
                id: existing_id,
                name: existing_name,
                builtin: false,
                ..SkillRecord::default()
            };
            if skill_folder_slug(&existing_skill) == slug {
                bail!("a skill with the same folder name `{slug}` already exists");
            }
        }
        let previous_name: Option<String> = transaction
            .query_row(
                "SELECT name FROM skills WHERE project_id = ?1 AND id = ?2",
                params![project_id, skill_id],
                |row| row.get(0),
            )
            .optional()?;
        let before_skill = artifact_snapshot(&transaction, project_id, "skill", skill_id)?;
        let changed = transaction.execute(
            "UPDATE skills SET name = ?1, description = ?2, instructions = ?3, updated_at = ?4
             WHERE project_id = ?5 AND id = ?6",
            params![
                name,
                description.trim(),
                instructions,
                now,
                project_id,
                skill_id
            ],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        if let Some((title, after_text)) =
            artifact_snapshot(&transaction, project_id, "skill", skill_id)?
        {
            let before_text = before_skill.as_ref().map(|(_, text)| text.as_str());
            record_artifact_change_in(
                &transaction,
                project_id,
                "skill",
                skill_id,
                &title,
                if before_text.is_some() {
                    "modified"
                } else {
                    "added"
                },
                before_text,
                Some(&after_text),
                "user",
            )?;
        }
        let created_at: String = transaction.query_row(
            "SELECT created_at FROM skills WHERE project_id = ?1 AND id = ?2",
            params![project_id, skill_id],
            |row| row.get(0),
        )?;
        transaction.commit()?;
        drop(connection);
        let skill = SkillRecord {
            id: skill_id.to_owned(),
            name: name.to_owned(),
            description: description.trim().to_owned(),
            instructions: instructions.to_owned(),
            builtin: false,
            created_at,
            updated_at: now,
        };
        let canonical = canonical_root(root)?;
        let root_path = Path::new(&canonical);
        write_skill_file_with(root_path, &skill, true)?;
        if let Some(previous_name) = previous_name {
            let previous = SkillRecord {
                id: skill_id.to_owned(),
                name: previous_name,
                builtin: false,
                ..SkillRecord::default()
            };
            for previous_slug in skill_disk_slugs(root_path, &previous) {
                if previous_slug != slug {
                    remove_owned_skill_folder(root_path, &previous_slug);
                    ignore_unowned_skill_folder(root_path, &previous_slug)?;
                }
            }
        }
        let legacy_slug = skill_slug(skill_id);
        if legacy_slug != slug {
            remove_skill_folder(root_path, &legacy_slug);
        }
        Ok(Some(skill))
    }

    /// Deletes a custom skill; the builtin skill can never be deleted.
    pub fn delete_skill(&self, root: &Path, skill_id: &str) -> Result<bool> {
        if skill_id == DEFAULT_SKILL_ID {
            bail!("the builtin skill cannot be deleted");
        }
        if is_builtin_skill_id(skill_id) {
            bail!("skill `{skill_id}` is built-in and read-only; it cannot be deleted");
        }
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, root)?;
        let deleted_name: Option<String> = tx
            .query_row(
                "SELECT name FROM skills WHERE project_id = ?1 AND id = ?2",
                params![project_id, skill_id],
                |row| row.get(0),
            )
            .optional()?;
        let before_skill = artifact_snapshot(&tx, project_id, "skill", skill_id)?;
        let deleted = tx.execute(
            "DELETE FROM skills WHERE project_id = ?1 AND id = ?2",
            params![project_id, skill_id],
        )?;
        if deleted > 0 {
            if let Some((title, before_text)) = before_skill {
                record_artifact_change_in(
                    &tx,
                    project_id,
                    "skill",
                    skill_id,
                    &title,
                    "removed",
                    Some(&before_text),
                    None,
                    "user",
                )?;
            }
            let mut state = Self::load_goal_state(&tx, project_id)?;
            if state.active_skill_id == skill_id {
                state.active_skill_id = DEFAULT_SKILL_ID.to_owned();
                let now = Utc::now().to_rfc3339();
                Self::write_goal_state(&tx, project_id, &state, &now)?;
            }
        }
        tx.commit()?;
        if deleted > 0 {
            let canonical = canonical_root(root)?;
            let root_path = Path::new(&canonical);
            if let Some(name) = deleted_name {
                let skill = SkillRecord {
                    id: skill_id.to_owned(),
                    name,
                    builtin: false,
                    ..SkillRecord::default()
                };
                for slug in skill_disk_slugs(root_path, &skill) {
                    remove_owned_skill_folder(root_path, &slug);
                    ignore_unowned_skill_folder(root_path, &slug)?;
                }
            }
            remove_skill_folder(root_path, &skill_slug(skill_id));
        }
        Ok(deleted > 0)
    }
}
