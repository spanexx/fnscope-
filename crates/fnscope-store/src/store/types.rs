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

/// One conversation checkpoint summarizing archived messages through `through_seq`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AssistantCompaction {
    /// Stable `ac_<hex>` identity.
    pub id: String,
    /// Owning assistant session.
    pub assistant_session_id: String,
    /// Canonical project scope that owns the session.
    pub project_scope_id: String,
    /// Session owner key (`main` or `watcher:<id>`).
    pub owner_key: String,
    /// Highest archived message seq covered by the summary.
    pub through_seq: i64,
    /// `auto`, `manual` or `overflow`.
    pub reason: String,
    /// `running`, `completed` or `failed`.
    pub status: String,
    /// Markdown checkpoint summary, or failure detail for failed rows.
    pub summary: String,
    /// Estimated prompt tokens before this compaction.
    pub tokens_before: i64,
    /// Estimated prompt tokens after this compaction.
    pub tokens_after: i64,
    /// Recent verbatim token budget requested by settings.
    pub keep_tokens: i64,
    /// Model that wrote the summary, when known.
    pub model: Option<String>,
    /// Creation instant.
    pub created_at: String,
    /// Completion or failure instant.
    pub completed_at: Option<String>,
}

impl Store {
    /// Creates a project type/model definition; names are unique case-insensitively.
    pub fn create_type(&self, root: &Path, input: &TypeDefinition) -> Result<TypeDefinition> {
        let name = input.name.trim();
        if name.is_empty() {
            bail!("type name is required");
        }
        let id = if input.id.trim().is_empty() {
            new_assistant_id("type")
        } else {
            let id = input.id.trim().to_owned();
            if id.len() > 128
                || !id.bytes().all(|byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'-')
                })
            {
                bail!("invalid type id: {id}");
            }
            id
        };
        let kind = if input.kind.trim().is_empty() {
            "model".to_owned()
        } else {
            input.kind.trim().to_ascii_lowercase()
        };
        let description = input
            .description
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned);
        let fields: Vec<SchemaField> = input
            .fields
            .iter()
            .enumerate()
            .map(|(index, field)| {
                let field_name = field.name.trim().to_owned();
                if field_name.is_empty() {
                    return Err(anyhow!("type field name is required"));
                }
                let field_id = if field.id.trim().is_empty() {
                    format!("field-{}", index + 1)
                } else {
                    field.id.trim().to_owned()
                };
                Ok(SchemaField {
                    id: field_id,
                    name: field_name,
                    field_type: field.field_type.trim().to_owned(),
                    required: field.required,
                    constraints: field.constraints.clone(),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let source_file = input
            .source_file
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned);
        let now = Utc::now().to_rfc3339();
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let existing = {
            let mut statement = connection
                .prepare("SELECT id, name FROM type_definitions WHERE project_id = ?1")?;
            let rows = statement.query_map([project_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let key = fnscope_model::type_name_key(name);
        for (existing_id, existing_name) in existing {
            if existing_id == id {
                bail!("type id already exists: {id}");
            }
            if fnscope_model::type_name_key(&existing_name) == key {
                bail!("a type or model named `{name}` already exists");
            }
        }
        let fields_json = serde_json::to_string(&fields)?;
        connection.execute(
            "INSERT INTO type_definitions
             (project_id, id, name, kind, description, fields_json, definition, source_file, origin, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
            params![
                project_id,
                id,
                name,
                kind,
                description.clone().unwrap_or_default(),
                fields_json,
                input.definition.trim(),
                source_file.clone(),
                if input.origin.trim().is_empty() {
                    "authored"
                } else {
                    input.origin.trim()
                },
                now,
            ],
        )?;
        Ok(TypeDefinition {
            id,
            name: name.to_owned(),
            kind,
            description,
            fields,
            definition: input.definition.trim().to_owned(),
            source_file,
            origin: if input.origin.trim().is_empty() {
                "authored".to_owned()
            } else {
                input.origin.trim().to_owned()
            },
            created_at: now.clone(),
            updated_at: now,
        })
    }

    /// Lists project type/model definitions in creation order.
    pub fn list_types(&self, root: &Path) -> Result<Vec<TypeDefinition>> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let mut statement = connection.prepare(
            "SELECT id, name, kind, description, fields_json, definition, source_file, origin, created_at, updated_at
             FROM type_definitions WHERE project_id = ?1 ORDER BY created_at ASC, id ASC",
        )?;
        let rows = statement.query_map([project_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, String>(9)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (
                id,
                name,
                kind,
                description,
                fields_json,
                definition,
                source_file,
                origin,
                created_at,
                updated_at,
            ) = row?;
            out.push(TypeDefinition {
                id,
                name,
                kind,
                description: Some(description).filter(|text| !text.is_empty()),
                fields: serde_json::from_str(&fields_json).unwrap_or_default(),
                definition,
                source_file,
                origin,
                created_at,
                updated_at,
            });
        }
        Ok(out)
    }

    /// Reads one type/model definition by id.
    pub fn get_type(&self, root: &Path, id: &str) -> Result<Option<TypeDefinition>> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let row = connection
            .query_row(
                "SELECT id, name, kind, description, fields_json, definition, source_file, origin, created_at, updated_at
                 FROM type_definitions WHERE project_id = ?1 AND id = ?2",
                params![project_id, id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, Option<String>>(6)?,
                        row.get::<_, String>(7)?,
                        row.get::<_, String>(8)?,
                        row.get::<_, String>(9)?,
                    ))
                },
            )
            .optional()?;
        Ok(row.map(
            |(
                id,
                name,
                kind,
                description,
                fields_json,
                definition,
                source_file,
                origin,
                created_at,
                updated_at,
            )| TypeDefinition {
                id,
                name,
                kind,
                description: Some(description).filter(|text| !text.is_empty()),
                fields: serde_json::from_str(&fields_json).unwrap_or_default(),
                definition,
                source_file,
                origin,
                created_at,
                updated_at,
            },
        ))
    }

    /// Updates one type/model definition while keeping its creation timestamp.
    pub fn update_type(
        &self,
        root: &Path,
        id: &str,
        input: &TypeDefinition,
    ) -> Result<Option<TypeDefinition>> {
        let existing = self.get_type(root, id)?;
        let Some(existing) = existing else {
            return Ok(None);
        };
        let name = input.name.trim();
        if name.is_empty() {
            bail!("type name is required");
        }
        let key = fnscope_model::type_name_key(name);
        let kind = if input.kind.trim().is_empty() {
            existing.kind.clone()
        } else {
            input.kind.trim().to_ascii_lowercase()
        };
        let description = input
            .description
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned);
        let fields: Vec<SchemaField> = input
            .fields
            .iter()
            .enumerate()
            .map(|(index, field)| {
                let field_name = field.name.trim().to_owned();
                if field_name.is_empty() {
                    return Err(anyhow!("type field name is required"));
                }
                let field_id = if field.id.trim().is_empty() {
                    format!("field-{}", index + 1)
                } else {
                    field.id.trim().to_owned()
                };
                Ok(SchemaField {
                    id: field_id,
                    name: field_name,
                    field_type: field.field_type.trim().to_owned(),
                    required: field.required,
                    constraints: field.constraints.clone(),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let now = Utc::now().to_rfc3339();
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let others = {
            let mut statement = connection.prepare(
                "SELECT id, name FROM type_definitions WHERE project_id = ?1 AND id <> ?2",
            )?;
            let rows = statement.query_map(params![project_id, id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (other_id, other_name) in others {
            if fnscope_model::type_name_key(&other_name) == key {
                bail!("a type or model named `{name}` already exists");
            }
            let _ = other_id;
        }
        connection.execute(
            "UPDATE type_definitions SET name = ?1, kind = ?2, description = ?3, fields_json = ?4,
                definition = ?5, source_file = ?6, updated_at = ?7
             WHERE project_id = ?8 AND id = ?9",
            params![
                name,
                kind,
                description.clone().unwrap_or_default(),
                serde_json::to_string(&fields)?,
                input.definition.trim(),
                input
                    .source_file
                    .as_deref()
                    .map(str::trim)
                    .filter(|text| !text.is_empty()),
                now,
                project_id,
                id,
            ],
        )?;
        Ok(Some(TypeDefinition {
            id: id.to_owned(),
            name: name.to_owned(),
            kind,
            description,
            fields,
            definition: input.definition.trim().to_owned(),
            source_file: input
                .source_file
                .as_deref()
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_owned),
            origin: existing.origin,
            created_at: existing.created_at,
            updated_at: now,
        }))
    }

    /// Deletes one type/model definition; returns false when it did not exist.
    pub fn delete_type(&self, root: &Path, id: &str) -> Result<bool> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let deleted = connection.execute(
            "DELETE FROM type_definitions WHERE project_id = ?1 AND id = ?2",
            params![project_id, id],
        )?;
        Ok(deleted > 0)
    }
}
