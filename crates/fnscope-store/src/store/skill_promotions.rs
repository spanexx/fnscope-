//! Promotion gate proposals from a project skill to the user-global skill store.

use std::path::Path;

use anyhow::{bail, Result};
use chrono::Utc;
use fnscope_model::{is_builtin_skill_id, skill_folder_slug, SkillRecord};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::global_skills::{
    find_global_skill_in, global_skill_provenance_in, global_skill_rows_in,
    remove_global_skill_folder, write_global_skill_file,
};
use crate::*;

/// One promotion proposal awaiting explicit approval or rejection.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillPromotion {
    /// Stable `promo_<hex>` identity.
    pub id: String,
    /// Project root that owns the source skill.
    pub project_root: String,
    /// Source project skill id.
    pub source_skill_id: String,
    /// Snapshot of the proposed global skill name.
    pub name: String,
    /// Snapshot of the proposed global description.
    pub description: String,
    /// Snapshot of the proposed global instructions.
    pub instructions: String,
    /// `proposed | approved | rejected`.
    pub status: String,
    /// Creation instant.
    pub created_at: String,
    /// Resolution instant once approved/rejected.
    pub resolved_at: Option<String>,
    /// Global skill id created or updated on approval.
    pub resolved_global_skill_id: Option<String>,
}

impl Store {
    /// Proposes promoting one active project skill to the user-global store.
    pub fn propose_skill_promotion(&self, root: &Path, skill_id: &str) -> Result<SkillPromotion> {
        if skill_id == DEFAULT_SKILL_ID || is_builtin_skill_id(skill_id) {
            bail!("built-in skills cannot be promoted to the global store");
        }
        let _ = self.reconcile_skill_files(root)?;
        let project_root = canonical_root(root)?;
        let now = Utc::now().to_rfc3339();
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, root)?;
        let Some(skill) = find_custom_skill_in(&tx, project_id, skill_id, false)? else {
            bail!("skill `{skill_id}` was not found or is archived");
        };
        if let Some(existing) = find_proposed_in(&tx, &project_root, &skill.id)? {
            return Ok(existing);
        }
        let id = new_assistant_id("promo");
        tx.execute(
            "INSERT INTO skill_promotions
             (id, project_root, source_skill_id, name, description, instructions, status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'proposed', ?7)",
            params![
                id,
                project_root,
                skill.id,
                skill.name,
                skill.description,
                skill.instructions,
                now
            ],
        )?;
        let promotion = get_promotion_in(&tx, &id)?.expect("inserted promotion");
        tx.commit()?;
        Ok(promotion)
    }

    /// Lists promotion proposals; `status` filters by `proposed|approved|rejected`.
    pub fn list_skill_promotions(&self, status: Option<&str>) -> Result<Vec<SkillPromotion>> {
        let connection = self.lock();
        let status = status.map(str::trim).filter(|value| !value.is_empty());
        let mut statement = connection.prepare(
            "SELECT id, project_root, source_skill_id, name, description, instructions, status,
                    created_at, resolved_at, resolved_global_skill_id
             FROM skill_promotions
             WHERE (?1 IS NULL OR status = ?1)
             ORDER BY created_at DESC, id DESC",
        )?;
        let rows = statement.query_map(params![status], map_promotion)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Reads one promotion proposal by id.
    pub fn get_skill_promotion(&self, id: &str) -> Result<Option<SkillPromotion>> {
        let connection = self.lock();
        get_promotion_in(&connection, id)
    }

    /// Approves one proposed promotion and writes/updates the global skill.
    pub fn approve_skill_promotion(&self, id: &str) -> Result<SkillPromotion> {
        let _ = self.reconcile_global_skill_files()?;
        let dir = self.global_skills_dir();
        let now = Utc::now().to_rfc3339();
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let Some(promotion) = get_promotion_in(&tx, id)? else {
            bail!("promotion `{id}` was not found");
        };
        if promotion.status != "proposed" {
            bail!("promotion `{id}` is already {}", promotion.status);
        }
        let template = SkillRecord {
            name: promotion.name.clone(),
            builtin: false,
            ..SkillRecord::default()
        };
        let slug = skill_folder_slug(&template);
        if is_builtin_skill_id(&slug) || slug.starts_with("fnscope-") {
            bail!("global skill name conflicts with a built-in skill folder `{slug}`");
        }
        let existing = find_existing_global_in(&tx, &promotion.name, &slug)?;
        let global_id = if let Some((existing_id, existing_name)) = existing {
            let provenance = global_skill_provenance_in(&tx, &existing_id)?;
            let same_source = provenance
                .as_ref()
                .map(|(root, source)| {
                    root == &promotion.project_root && source == &promotion.source_skill_id
                })
                .unwrap_or(false);
            if !same_source {
                bail!(
                    "global skill `{existing_name}` already exists with another source; edit or delete it before approving"
                );
            }
            let previous = SkillRecord {
                id: existing_id.clone(),
                name: existing_name,
                builtin: false,
                ..SkillRecord::default()
            };
            let previous_slug = skill_folder_slug(&previous);
            let skill = SkillRecord {
                id: existing_id.clone(),
                name: promotion.name.clone(),
                description: promotion.description.clone(),
                instructions: promotion.instructions.clone(),
                builtin: false,
                archived: false,
                created_at: Utc::now().to_rfc3339(),
                updated_at: now.clone(),
            };
            write_global_skill_file(&dir, &skill)?;
            if previous_slug != slug {
                remove_global_skill_folder(&dir, &previous_slug);
            }
            tx.execute(
                "UPDATE global_skills
                 SET name = ?1, description = ?2, instructions = ?3, updated_at = ?4
                 WHERE id = ?5",
                params![
                    promotion.name,
                    promotion.description,
                    promotion.instructions,
                    now,
                    existing_id
                ],
            )?;
            existing_id
        } else {
            let global_id = new_assistant_id("gskill");
            let skill = SkillRecord {
                id: global_id.clone(),
                name: promotion.name.clone(),
                description: promotion.description.clone(),
                instructions: promotion.instructions.clone(),
                builtin: false,
                archived: false,
                created_at: now.clone(),
                updated_at: now.clone(),
            };
            write_global_skill_file(&dir, &skill)?;
            tx.execute(
                "INSERT INTO global_skills
                 (id, name, description, instructions, source_project_root, source_skill_id,
                  created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
                params![
                    global_id,
                    promotion.name,
                    promotion.description,
                    promotion.instructions,
                    promotion.project_root,
                    promotion.source_skill_id,
                    now
                ],
            )?;
            global_id
        };
        tx.execute(
            "UPDATE skill_promotions
             SET status = 'approved', resolved_at = ?1, resolved_global_skill_id = ?2
             WHERE id = ?3",
            params![now, global_id, id],
        )?;
        let resolved = get_promotion_in(&tx, id)?.expect("resolved promotion");
        tx.commit()?;
        Ok(resolved)
    }

    /// Rejects one proposed promotion without touching the global store.
    pub fn reject_skill_promotion(&self, id: &str) -> Result<SkillPromotion> {
        let now = Utc::now().to_rfc3339();
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let Some(promotion) = get_promotion_in(&tx, id)? else {
            bail!("promotion `{id}` was not found");
        };
        if promotion.status != "proposed" {
            bail!("promotion `{id}` is already {}", promotion.status);
        }
        tx.execute(
            "UPDATE skill_promotions SET status = 'rejected', resolved_at = ?1 WHERE id = ?2",
            params![now, id],
        )?;
        let resolved = get_promotion_in(&tx, id)?.expect("rejected promotion");
        tx.commit()?;
        Ok(resolved)
    }
}

fn find_proposed_in(
    connection: &Connection,
    project_root: &str,
    source_skill_id: &str,
) -> Result<Option<SkillPromotion>> {
    Ok(connection
        .query_row(
            "SELECT id, project_root, source_skill_id, name, description, instructions, status,
                    created_at, resolved_at, resolved_global_skill_id
             FROM skill_promotions
             WHERE project_root = ?1 AND source_skill_id = ?2 AND status = 'proposed'
             ORDER BY created_at DESC, id DESC LIMIT 1",
            params![project_root, source_skill_id],
            map_promotion,
        )
        .optional()?)
}

fn find_existing_global_in(
    connection: &Connection,
    name: &str,
    slug: &str,
) -> Result<Option<(String, String)>> {
    for (skill, _, _) in global_skill_rows_in(connection)? {
        let candidate = SkillRecord {
            id: skill.id.clone(),
            name: skill.name.clone(),
            builtin: false,
            ..SkillRecord::default()
        };
        if skill.name.eq_ignore_ascii_case(name) || skill_folder_slug(&candidate) == slug {
            return Ok(Some((skill.id, skill.name)));
        }
    }
    let _ = find_global_skill_in(connection, slug)?;
    Ok(None)
}

fn get_promotion_in(connection: &Connection, id: &str) -> Result<Option<SkillPromotion>> {
    Ok(connection
        .query_row(
            "SELECT id, project_root, source_skill_id, name, description, instructions, status,
                    created_at, resolved_at, resolved_global_skill_id
             FROM skill_promotions WHERE id = ?1",
            params![id],
            map_promotion,
        )
        .optional()?)
}

fn map_promotion(row: &rusqlite::Row<'_>) -> rusqlite::Result<SkillPromotion> {
    Ok(SkillPromotion {
        id: row.get(0)?,
        project_root: row.get(1)?,
        source_skill_id: row.get(2)?,
        name: row.get(3)?,
        description: row.get(4)?,
        instructions: row.get(5)?,
        status: row.get(6)?,
        created_at: row.get(7)?,
        resolved_at: row.get(8)?,
        resolved_global_skill_id: row.get(9)?,
    })
}
