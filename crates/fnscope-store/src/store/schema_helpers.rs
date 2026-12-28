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

/// Collects every schema id already stored for a project.
pub(crate) fn known_schema_ids(
    connection: &Connection,
    project_id: i64,
) -> Result<BTreeSet<String>> {
    let mut statement = connection.prepare("SELECT id FROM schemas WHERE project_id = ?1")?;
    let rows = statement.query_map([project_id], |row| row.get::<_, String>(0))?;
    let mut ids = BTreeSet::new();
    for row in rows {
        ids.insert(row?);
    }
    Ok(ids)
}

/// Collects every draft id already stored for a project, optionally keeping one id.
pub(crate) fn known_draft_ids(
    connection: &Connection,
    project_id: i64,
    include: Option<&str>,
) -> Result<BTreeSet<String>> {
    let mut statement =
        connection.prepare("SELECT id FROM draft_functions WHERE project_id = ?1")?;
    let rows = statement.query_map([project_id], |row| row.get::<_, String>(0))?;
    let mut ids = BTreeSet::new();
    for row in rows {
        ids.insert(row?);
    }
    if let Some(id) = include {
        ids.insert(id.to_owned());
    }
    Ok(ids)
}

/// Rejects a relation that names neither itself nor another stored schema.
pub(crate) fn validate_relation_targets(
    schema: &SchemaRecord,
    known: &BTreeSet<String>,
) -> Result<()> {
    for relation in &schema.relations {
        if relation.target_schema_id != schema.id && !known.contains(&relation.target_schema_id) {
            bail!(
                "relation {:?} targets unknown schema {:?}",
                relation.id,
                relation.target_schema_id
            );
        }
    }
    Ok(())
}

/// Rejects a draft edge that names a schema or peer draft the project does not store.
pub(crate) fn validate_draft_edge_targets(
    draft: &DraftFnRecord,
    known_schemas: &BTreeSet<String>,
    known_drafts: &BTreeSet<String>,
) -> Result<()> {
    for edge in &draft.edges {
        match edge.target_kind.as_str() {
            "schema" => {
                if !known_schemas.contains(&edge.target_id) {
                    bail!(
                        "edge {:?} targets unknown schema {:?}",
                        edge.id,
                        edge.target_id
                    );
                }
            }
            "draft" => {
                if !known_drafts.contains(&edge.target_id) {
                    bail!(
                        "edge {:?} targets unknown draft {:?}",
                        edge.id,
                        edge.target_id
                    );
                }
            }
            other => bail!(
                "edge {:?} has invalid targetKind {:?} (expected schema or draft)",
                edge.id,
                other
            ),
        }
    }
    Ok(())
}

/// Writes ordered field and relation rows for an already-written schema row.
pub(crate) fn insert_schema_children(
    connection: &Connection,
    project_id: i64,
    schema: &SchemaRecord,
) -> Result<()> {
    for (position, field) in schema.fields.iter().enumerate() {
        let constraints =
            serde_json::to_string(&field.constraints).context("encoding field constraints")?;
        connection.execute(
            "INSERT INTO schema_fields
             (project_id, schema_id, id, position, name, field_type, required, constraints_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                project_id,
                schema.id,
                field.id,
                position as i64,
                field.name,
                field.field_type,
                if field.required { 1 } else { 0 },
                constraints
            ],
        )?;
    }
    for (position, relation) in schema.relations.iter().enumerate() {
        connection.execute(
            "INSERT INTO schema_relations
             (project_id, schema_id, id, position, kind, target_schema_id, source_field, label)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                project_id,
                schema.id,
                relation.id,
                position as i64,
                relation.kind,
                relation.target_schema_id,
                relation.source_field,
                relation.label
            ],
        )?;
    }
    Ok(())
}

/// Merges one scanned candidate into an existing scanned/synced schema.
///
/// Matching fields keep their id and constraint map while taking the new type/required;
/// matching relations keep their id. New members receive generated ids.
pub(crate) fn merge_scanned_schema(
    existing: &SchemaRecord,
    candidate: &SchemaRecord,
) -> SchemaRecord {
    let fields = candidate
        .fields
        .iter()
        .map(|field| {
            let previous = existing
                .fields
                .iter()
                .find(|existing| existing.name.eq_ignore_ascii_case(&field.name));
            SchemaField {
                id: previous
                    .map(|previous| previous.id.clone())
                    .unwrap_or_default(),
                name: field.name.clone(),
                field_type: field.field_type.clone(),
                required: field.required,
                constraints: previous
                    .map(|previous| previous.constraints.clone())
                    .unwrap_or_else(|| field.constraints.clone()),
            }
        })
        .collect();
    let relations = candidate
        .relations
        .iter()
        .map(|relation| {
            let previous = existing.relations.iter().find(|existing| {
                existing.target_schema_id == relation.target_schema_id
                    && existing.kind == relation.kind
                    && existing.label == relation.label
                    && existing.source_field == relation.source_field
            });
            SchemaRelation {
                id: previous
                    .map(|previous| previous.id.clone())
                    .unwrap_or_default(),
                kind: relation.kind.clone(),
                target_schema_id: relation.target_schema_id.clone(),
                source_field: relation.source_field.clone(),
                label: relation.label.clone(),
            }
        })
        .collect();
    let mut merged = SchemaRecord {
        id: existing.id.clone(),
        name: existing.name.clone(),
        description: existing.description.clone(),
        fields,
        relations,
        origin: candidate.origin.clone(),
        source_file: candidate.source_file.clone(),
    };
    merged.ensure_ids();
    merged
}

/// Reads every schema, field and relation row for one project in creation order.
pub(crate) fn load_project_schemas(
    connection: &Connection,
    project_id: i64,
) -> Result<Vec<SchemaRecord>> {
    let mut schemas = Vec::new();
    {
        let mut statement = connection.prepare(
            "SELECT id, name, description, origin, source_file FROM schemas
             WHERE project_id = ?1 ORDER BY position, id",
        )?;
        let rows = statement.query_map([project_id], |row| {
            Ok(SchemaRecord {
                id: row.get(0)?,
                name: row.get(1)?,
                description: row.get(2)?,
                fields: Vec::new(),
                relations: Vec::new(),
                origin: row.get(3)?,
                source_file: row.get(4)?,
            })
        })?;
        for row in rows {
            schemas.push(row?);
        }
    }
    let mut fields_by: BTreeMap<String, Vec<SchemaField>> = BTreeMap::new();
    {
        let mut statement = connection.prepare(
            "SELECT schema_id, id, name, field_type, required, constraints_json
             FROM schema_fields WHERE project_id = ?1 ORDER BY position",
        )?;
        let rows = statement.query_map([project_id], |row| {
            let constraints_json: String = row.get(5)?;
            Ok((
                row.get::<_, String>(0)?,
                SchemaField {
                    id: row.get(1)?,
                    name: row.get(2)?,
                    field_type: row.get(3)?,
                    required: row.get::<_, i64>(4)? != 0,
                    constraints: serde_json::from_str(&constraints_json).unwrap_or_default(),
                },
            ))
        })?;
        for row in rows {
            let (schema_id, field) = row?;
            fields_by.entry(schema_id).or_default().push(field);
        }
    }
    let mut relations_by: BTreeMap<String, Vec<SchemaRelation>> = BTreeMap::new();
    {
        let mut statement = connection.prepare(
            "SELECT schema_id, id, kind, target_schema_id, source_field, label
             FROM schema_relations WHERE project_id = ?1 ORDER BY position",
        )?;
        let rows = statement.query_map([project_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                SchemaRelation {
                    id: row.get(1)?,
                    kind: row.get(2)?,
                    target_schema_id: row.get(3)?,
                    source_field: row.get(4)?,
                    label: row.get(5)?,
                },
            ))
        })?;
        for row in rows {
            let (schema_id, relation) = row?;
            relations_by.entry(schema_id).or_default().push(relation);
        }
    }
    for schema in &mut schemas {
        schema.fields = fields_by.remove(&schema.id).unwrap_or_default();
        schema.relations = relations_by.remove(&schema.id).unwrap_or_default();
    }
    Ok(schemas)
}

/// Reads one schema's ordered fields.
pub(crate) fn load_schema_fields(
    connection: &Connection,
    project_id: i64,
    schema_id: &str,
) -> Result<Vec<SchemaField>> {
    let mut statement = connection.prepare(
        "SELECT id, name, field_type, required, constraints_json
         FROM schema_fields WHERE project_id = ?1 AND schema_id = ?2 ORDER BY position",
    )?;
    let rows = statement.query_map(params![project_id, schema_id], |row| {
        let constraints_json: String = row.get(4)?;
        Ok(SchemaField {
            id: row.get(0)?,
            name: row.get(1)?,
            field_type: row.get(2)?,
            required: row.get::<_, i64>(3)? != 0,
            constraints: serde_json::from_str(&constraints_json).unwrap_or_default(),
        })
    })?;
    let mut fields = Vec::new();
    for row in rows {
        fields.push(row?);
    }
    Ok(fields)
}

/// Reads one schema's ordered relations.
pub(crate) fn load_schema_relations(
    connection: &Connection,
    project_id: i64,
    schema_id: &str,
) -> Result<Vec<SchemaRelation>> {
    let mut statement = connection.prepare(
        "SELECT id, kind, target_schema_id, source_field, label
         FROM schema_relations WHERE project_id = ?1 AND schema_id = ?2 ORDER BY position",
    )?;
    let rows = statement.query_map(params![project_id, schema_id], |row| {
        Ok(SchemaRelation {
            id: row.get(0)?,
            kind: row.get(1)?,
            target_schema_id: row.get(2)?,
            source_field: row.get(3)?,
            label: row.get(4)?,
        })
    })?;
    let mut relations = Vec::new();
    for row in rows {
        relations.push(row?);
    }
    Ok(relations)
}
