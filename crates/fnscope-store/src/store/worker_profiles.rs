//! Global worker specialist profiles for durable sub-agents (schema 41).

use anyhow::{bail, Result};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::*;

/// Maximum concurrent workers allowed by default when no profile sets a cap.
pub const DEFAULT_MAX_CONCURRENT_WORKERS: i64 = 4;

/// Built-in specialist profile ids; immutable and seeded once per store.
pub const BUILTIN_WORKER_REVIEW: &str = "builtin-review";
/// Built-in implementation profile id.
pub const BUILTIN_WORKER_IMPLEMENT: &str = "builtin-implement";
/// Built-in research profile id.
pub const BUILTIN_WORKER_RESEARCH: &str = "builtin-research";

/// A named specialist worker profile (strengths, instructions, model, skills and tool policy).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkerProfile {
    /// Stable `builtin-*` or `wprof_<hex>` identity.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Short description of the specialist.
    pub description: String,
    /// Extra system/context instructions for workers using this profile.
    pub instructions: String,
    /// Default `explore | plan | build` subagent type.
    pub subagent_type: String,
    /// Optional model override; empty inherits the parent model.
    pub model: String,
    /// Optional thinking override; empty inherits the parent thinking.
    pub thinking: String,
    /// Default skill references (project/global/builtin ids or slugs).
    pub skills: Vec<String>,
    /// Optional tool allowlist; empty means the engine default policy.
    pub allowed_tools: Vec<String>,
    /// Maximum concurrent active workers when this profile is used.
    pub max_concurrent: i64,
    /// True for code-owned built-in profiles (read-only).
    pub builtin: bool,
    /// Creation instant.
    pub created_at: String,
    /// Last update instant.
    pub updated_at: String,
}

impl WorkerProfile {
    fn validate(&self) -> Result<()> {
        let name = self.name.trim();
        if name.is_empty() {
            bail!("worker profile name is required");
        }
        if !matches!(self.subagent_type.trim(), "explore" | "plan" | "build") {
            bail!(
                "worker profile subagentType must be explore, plan or build (got `{}`)",
                self.subagent_type
            );
        }
        Ok(())
    }
}

impl Store {
    /// Seeds the code-owned built-in specialist profiles once per store.
    pub fn seed_builtin_worker_profiles(&self) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let connection = self.lock();
        for (id, name, description, instructions, kind, skills) in [
            (
                BUILTIN_WORKER_REVIEW,
                "Review",
                "Review changes for bugs, regressions and missing tests.",
                "You are a specialist review worker. Inspect the requested change, name concrete defects with file/line evidence, and report findings without making edits.",
                "explore",
                "[]",
            ),
            (
                BUILTIN_WORKER_IMPLEMENT,
                "Implement",
                "Implement a scoped change with tests and a concise report.",
                "You are a specialist implementation worker. Make the smallest safe change, run focused checks, and report files changed and verification evidence.",
                "build",
                "[\"builtin-default\"]",
            ),
            (
                BUILTIN_WORKER_RESEARCH,
                "Research",
                "Read-only codebase research and synthesis.",
                "You are a specialist research worker. Gather evidence from the repository, summarize relevant paths and tradeoffs, and avoid unrelated changes.",
                "explore",
                "[\"builtin-default\"]",
            ),
        ] {
            connection.execute(
                "INSERT OR IGNORE INTO worker_profiles
                 (id, name, description, instructions, subagent_type, model, thinking, skills_json,
                  allowed_tools_json, max_concurrent, builtin, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, '', '', ?6, '[]', ?7, 1, ?8, ?8)",
                params![
                    id,
                    name,
                    description,
                    instructions,
                    kind,
                    skills,
                    DEFAULT_MAX_CONCURRENT_WORKERS,
                    now
                ],
            )?;
        }
        Ok(())
    }

    /// Lists built-in profiles followed by custom profiles.
    pub fn list_worker_profiles(&self) -> Result<Vec<WorkerProfile>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, name, description, instructions, subagent_type, model, thinking,
                    skills_json, allowed_tools_json, max_concurrent, builtin, created_at, updated_at
             FROM worker_profiles ORDER BY builtin DESC, created_at ASC, id ASC",
        )?;
        let rows = statement.query_map([], map_worker_profile)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Resolves a worker profile by exact id, display name or `review`/`implement`/`research` alias.
    pub fn get_worker_profile(&self, reference: &str) -> Result<Option<WorkerProfile>> {
        let reference = reference.trim();
        if reference.is_empty() {
            return Ok(None);
        }
        let connection = self.lock();
        if let Some(profile) = find_worker_profile_in(&connection, reference)? {
            return Ok(Some(profile));
        }
        Ok(None)
    }

    /// Creates a custom specialist profile; built-in ids/names are reserved.
    pub fn create_worker_profile(&self, input: &WorkerProfile) -> Result<WorkerProfile> {
        input.validate()?;
        let name = input.name.trim();
        if builtin_profile_name(name) {
            bail!("worker profile name `{name}` is reserved for a built-in profile");
        }
        let id = if input.id.trim().is_empty() {
            new_assistant_id("wprof")
        } else {
            input.id.trim().to_owned()
        };
        if id.starts_with("builtin-") {
            bail!("worker profile id `{id}` is reserved for a built-in profile");
        }
        let now = Utc::now().to_rfc3339();
        let created = input.created_at.trim();
        let created_at = if created.is_empty() {
            now
        } else {
            created.to_owned()
        };
        let skills_json = serde_json::to_string(&input.skills)?;
        let tools_json = serde_json::to_string(&input.allowed_tools)?;
        let max_concurrent = input.max_concurrent.clamp(1, 16);
        let connection = self.lock();
        let existing: Vec<(String, String)> = {
            let mut statement = connection.prepare("SELECT id, name FROM worker_profiles")?;
            let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (existing_id, existing_name) in existing {
            if existing_id == id || existing_name.eq_ignore_ascii_case(name) {
                bail!("a worker profile named `{name}` already exists");
            }
        }
        connection.execute(
            "INSERT INTO worker_profiles
             (id, name, description, instructions, subagent_type, model, thinking, skills_json,
              allowed_tools_json, max_concurrent, builtin, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0, ?11, ?11)",
            params![
                id,
                name,
                input.description.trim(),
                input.instructions.trim(),
                input.subagent_type.trim(),
                input.model.trim(),
                input.thinking.trim(),
                skills_json,
                tools_json,
                max_concurrent,
                created_at
            ],
        )?;
        Ok(WorkerProfile {
            id,
            name: name.to_owned(),
            description: input.description.trim().to_owned(),
            instructions: input.instructions.trim().to_owned(),
            subagent_type: input.subagent_type.trim().to_owned(),
            model: input.model.trim().to_owned(),
            thinking: input.thinking.trim().to_owned(),
            skills: input.skills.clone(),
            allowed_tools: input.allowed_tools.clone(),
            max_concurrent,
            builtin: false,
            created_at,
            updated_at: input.updated_at.trim().to_owned(),
        })
    }

    /// Updates a custom profile; built-in profiles are read-only.
    pub fn update_worker_profile(
        &self,
        id: &str,
        input: &WorkerProfile,
    ) -> Result<Option<WorkerProfile>> {
        input.validate()?;
        if id.starts_with("builtin-") {
            bail!("built-in worker profile `{id}` is read-only");
        }
        let name = input.name.trim();
        if builtin_profile_name(name) {
            bail!("worker profile name `{name}` is reserved for a built-in profile");
        }
        let now = Utc::now().to_rfc3339();
        let skills_json = serde_json::to_string(&input.skills)?;
        let tools_json = serde_json::to_string(&input.allowed_tools)?;
        let max_concurrent = input.max_concurrent.clamp(1, 16);
        let connection = self.lock();
        let existing: Option<(String, String, String)> = connection
            .query_row(
                "SELECT id, name, created_at FROM worker_profiles WHERE id = ?1",
                params![id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let Some((_id, _old_name, created_at)) = existing else {
            return Ok(None);
        };
        let conflict: Option<String> = connection
            .query_row(
                "SELECT name FROM worker_profiles WHERE id <> ?1 AND lower(name) = lower(?2) LIMIT 1",
                params![id, name],
                |row| row.get(0),
            )
            .optional()?;
        if conflict.is_some() {
            bail!("a worker profile named `{name}` already exists");
        }
        let changed = connection.execute(
            "UPDATE worker_profiles
             SET name = ?1, description = ?2, instructions = ?3, subagent_type = ?4,
                 model = ?5, thinking = ?6, skills_json = ?7, allowed_tools_json = ?8,
                 max_concurrent = ?9, updated_at = ?10
             WHERE id = ?11",
            params![
                name,
                input.description.trim(),
                input.instructions.trim(),
                input.subagent_type.trim(),
                input.model.trim(),
                input.thinking.trim(),
                skills_json,
                tools_json,
                max_concurrent,
                now,
                id
            ],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        Ok(Some(WorkerProfile {
            id: id.to_owned(),
            name: name.to_owned(),
            description: input.description.trim().to_owned(),
            instructions: input.instructions.trim().to_owned(),
            subagent_type: input.subagent_type.trim().to_owned(),
            model: input.model.trim().to_owned(),
            thinking: input.thinking.trim().to_owned(),
            skills: input.skills.clone(),
            allowed_tools: input.allowed_tools.clone(),
            max_concurrent,
            builtin: false,
            created_at,
            updated_at: now,
        }))
    }

    /// Deletes a custom profile; built-in profiles cannot be deleted.
    pub fn delete_worker_profile(&self, id: &str) -> Result<bool> {
        if id.starts_with("builtin-") {
            bail!("built-in worker profile `{id}` cannot be deleted");
        }
        let connection = self.lock();
        let deleted =
            connection.execute("DELETE FROM worker_profiles WHERE id = ?1", params![id])?;
        Ok(deleted > 0)
    }
}

fn builtin_profile_name(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_lowercase().as_str(),
        "review" | "implement" | "research"
    )
}

fn find_worker_profile_in(
    connection: &Connection,
    reference: &str,
) -> Result<Option<WorkerProfile>> {
    let reference = reference.trim();
    let alias = format!("builtin-{reference}");
    let sql = "SELECT id, name, description, instructions, subagent_type, model, thinking,
                      skills_json, allowed_tools_json, max_concurrent, builtin, created_at, updated_at
               FROM worker_profiles
               WHERE id = ?1 OR lower(name) = lower(?1) OR id = ?2
               LIMIT 1";
    Ok(connection
        .query_row(sql, params![reference, alias], map_worker_profile)
        .optional()?)
}

fn map_worker_profile(row: &rusqlite::Row<'_>) -> rusqlite::Result<WorkerProfile> {
    let skills_json: String = row.get(7)?;
    let tools_json: String = row.get(8)?;
    Ok(WorkerProfile {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        instructions: row.get(3)?,
        subagent_type: row.get(4)?,
        model: row.get(5)?,
        thinking: row.get(6)?,
        skills: serde_json::from_str(&skills_json).unwrap_or_default(),
        allowed_tools: serde_json::from_str(&tools_json).unwrap_or_default(),
        max_concurrent: row.get(9)?,
        builtin: row.get::<_, i64>(10)? != 0,
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

/// Parses a JSON string array, returning an empty list for malformed/absent values.
pub fn parse_string_list(value: Option<&serde_json::Value>) -> Vec<String> {
    value
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}
