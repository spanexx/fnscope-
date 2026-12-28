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

/// Writes ordered input, step and edge rows for an already-written draft row.
pub(crate) fn insert_draft_children(
    connection: &Connection,
    project_id: i64,
    draft: &DraftFnRecord,
) -> Result<()> {
    for (position, input) in draft.inputs.iter().enumerate() {
        connection.execute(
            "INSERT INTO draft_fn_inputs
             (project_id, fn_id, id, position, name, field_type, required, default_value)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                project_id,
                draft.id,
                input.id,
                position as i64,
                input.name,
                input.field_type,
                if input.required { 1 } else { 0 },
                input.default,
            ],
        )?;
    }
    for (position, step) in draft.steps.iter().enumerate() {
        connection.execute(
            "INSERT INTO draft_fn_steps (project_id, fn_id, id, position, title, detail, code, language)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                project_id,
                draft.id,
                step.id,
                position as i64,
                step.title,
                step.detail,
                step.code,
                step.language,
            ],
        )?;
    }
    for (position, edge) in draft.edges.iter().enumerate() {
        connection.execute(
            "INSERT INTO fn_schema_edges
             (project_id, fn_id, id, position, target_kind, target_id, target_schema_id, kind, label)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                project_id,
                draft.id,
                edge.id,
                position as i64,
                edge.target_kind,
                edge.target_id,
                edge.target_id,
                edge.kind,
                edge.label,
            ],
        )?;
    }
    Ok(())
}

/// Reads one draft's ordered inputs.
pub(crate) fn load_draft_inputs(
    connection: &Connection,
    project_id: i64,
    fn_id: &str,
) -> Result<Vec<DraftFnInput>> {
    let mut statement = connection.prepare(
        "SELECT id, name, field_type, required, default_value
         FROM draft_fn_inputs WHERE project_id = ?1 AND fn_id = ?2 ORDER BY position",
    )?;
    let rows = statement.query_map(params![project_id, fn_id], |row| {
        Ok(DraftFnInput {
            id: row.get(0)?,
            name: row.get(1)?,
            field_type: row.get(2)?,
            required: row.get::<_, i64>(3)? != 0,
            default: row.get(4)?,
        })
    })?;
    let mut inputs = Vec::new();
    for row in rows {
        inputs.push(row?);
    }
    Ok(inputs)
}

/// Reads one draft's ordered steps.
pub(crate) fn load_draft_steps(
    connection: &Connection,
    project_id: i64,
    fn_id: &str,
) -> Result<Vec<DraftFnStep>> {
    let mut statement = connection.prepare(
        "SELECT id, title, detail, code, language
         FROM draft_fn_steps WHERE project_id = ?1 AND fn_id = ?2 ORDER BY position",
    )?;
    let rows = statement.query_map(params![project_id, fn_id], |row| {
        Ok(DraftFnStep {
            id: row.get(0)?,
            title: row.get(1)?,
            detail: row.get(2)?,
            code: row.get(3)?,
            language: row.get(4)?,
        })
    })?;
    let mut steps = Vec::new();
    for row in rows {
        steps.push(row?);
    }
    Ok(steps)
}

/// Reads one draft's ordered schema edges.
pub(crate) fn load_draft_edges(
    connection: &Connection,
    project_id: i64,
    fn_id: &str,
) -> Result<Vec<FnSchemaEdge>> {
    let mut statement = connection.prepare(
        "SELECT id, target_kind, target_id, kind, label
         FROM fn_schema_edges WHERE project_id = ?1 AND fn_id = ?2 ORDER BY position",
    )?;
    let rows = statement.query_map(params![project_id, fn_id], |row| {
        Ok(FnSchemaEdge {
            id: row.get(0)?,
            fn_id: fn_id.to_owned(),
            target_kind: row.get(1)?,
            target_id: row.get(2)?,
            kind: row.get(3)?,
            label: row.get(4)?,
        })
    })?;
    let mut edges = Vec::new();
    for row in rows {
        edges.push(row?);
    }
    Ok(edges)
}
