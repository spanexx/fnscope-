//! Read-only skill lookups shared by goals, plans and strategy validation.

use std::path::Path;

use crate::*;
use anyhow::Result;
use fnscope_model::{builtin_skill, is_builtin_skill_id, skill_folder_slug};
use rusqlite::{params, Connection};

use super::global_skills::find_global_skill_in;

/// Loads custom project skill rows, optionally filtering archived state.
pub(crate) fn skill_rows_in(
    connection: &Connection,
    project_id: i64,
    archived: Option<bool>,
) -> Result<Vec<SkillRecord>> {
    let filter = match archived {
        Some(true) => " AND archived = 1",
        Some(false) => " AND archived = 0",
        None => "",
    };
    let sql = format!(
        "SELECT id, name, description, instructions, archived, created_at, updated_at
         FROM skills WHERE project_id = ?1{filter} ORDER BY created_at ASC, id ASC"
    );
    let mut statement = connection.prepare(&sql)?;
    let rows = statement.query_map([project_id], |row| {
        Ok(SkillRecord {
            id: row.get(0)?,
            name: row.get(1)?,
            description: row.get(2)?,
            instructions: row.get(3)?,
            builtin: false,
            archived: row.get::<_, i64>(4)? != 0,
            created_at: row.get(5)?,
            updated_at: row.get(6)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Finds a custom skill by exact id or folder slug/name slug.
pub(crate) fn find_custom_skill_in(
    connection: &Connection,
    project_id: i64,
    reference: &str,
    allow_archived: bool,
) -> Result<Option<SkillRecord>> {
    let reference = reference.trim();
    if reference.is_empty() {
        return Ok(None);
    }
    let rows = skill_rows_in(
        connection,
        project_id,
        if allow_archived { None } else { Some(false) },
    )?;
    if let Some(found) = rows.iter().find(|skill| skill.id == reference) {
        return Ok(Some(found.clone()));
    }
    let slug = skill_folder_slug(&SkillRecord {
        id: String::new(),
        name: reference.to_owned(),
        ..SkillRecord::default()
    });
    Ok(rows.into_iter().find(|skill| {
        let candidate = SkillRecord {
            id: skill.id.clone(),
            name: skill.name.clone(),
            builtin: false,
            ..SkillRecord::default()
        };
        skill_folder_slug(&candidate) == reference || skill_folder_slug(&candidate) == slug
    }))
}

/// Resolves a builtin or active custom skill reference (id or slug).
pub(crate) fn find_skill_in(
    connection: &Connection,
    project_id: i64,
    reference: &str,
    include_builtin: bool,
    allow_archived: bool,
) -> Result<Option<SkillRecord>> {
    let reference = reference.trim();
    if reference.is_empty() {
        return Ok(None);
    }
    if include_builtin && is_builtin_skill_id(reference) {
        return Ok(builtin_skill(reference));
    }
    if let Some(project_skill) =
        find_custom_skill_in(connection, project_id, reference, allow_archived)?
    {
        return Ok(Some(project_skill));
    }
    if let Some(global) = find_global_skill_in(connection, reference)? {
        return Ok(Some(global));
    }
    Ok(None)
}

/// Resolves a reference to the active skill id (builtin id or custom row id).
pub(crate) fn active_skill_id_in(
    connection: &Connection,
    project_id: i64,
    reference: &str,
) -> Result<Option<String>> {
    Ok(find_skill_in(connection, project_id, reference, true, false)?.map(|skill| skill.id))
}

/// Lists the project's archived custom skills after disk reconciliation.
pub(crate) fn archived_skills_for(store: &Store, root: &Path) -> Result<Vec<SkillRecord>> {
    store.reconcile_skill_files(root)?;
    let connection = store.lock();
    let project_id = Store::project_id_in(&connection, root)?;
    skill_rows_in(&connection, project_id, Some(true))
}

/// Marks one custom skill row archived in SQLite.
pub(crate) fn set_skill_archived_in(
    connection: &Connection,
    project_id: i64,
    skill_id: &str,
    now: &str,
) -> Result<()> {
    connection.execute(
        "UPDATE skills SET archived = 1, updated_at = ?1
         WHERE project_id = ?2 AND id = ?3",
        params![now, project_id, skill_id],
    )?;
    Ok(())
}
