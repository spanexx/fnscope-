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

/// Validates and trims an optional anchor; an empty anchor stores nothing.
pub(crate) fn normalize_annotation_anchor(
    anchor: Option<&AnnotationAnchor>,
) -> Result<Option<AnnotationAnchor>> {
    let Some(anchor) = anchor else {
        return Ok(None);
    };
    let after_step = anchor
        .after_step
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let field = anchor
        .field
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let line_range = match anchor.line_range.as_ref() {
        Some(range) => {
            if range.start == 0 || range.end == 0 || range.end < range.start {
                bail!("annotation line range must be 1-based with start <= end");
            }
            Some(range.clone())
        }
        None => None,
    };
    let normalized = AnnotationAnchor {
        after_step,
        field,
        line_range,
    };
    Ok((!normalized.is_empty()).then_some(normalized))
}

/// Maps one annotation row (columns in canonical order) to the model.
pub(crate) fn annotation_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Annotation> {
    let author: String = row.get(7)?;
    let author_kind_raw: Option<String> = row.get(12)?;
    let author_kind = author_kind_raw
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| {
            if author.eq_ignore_ascii_case("agent") {
                "agent".to_owned()
            } else {
                "user".to_owned()
            }
        });
    let anchor_json: Option<String> = row.get(13)?;
    let anchor = anchor_json
        .as_deref()
        .and_then(|raw| serde_json::from_str::<AnnotationAnchor>(raw).ok())
        .filter(|anchor| !anchor.is_empty());
    Ok(Annotation {
        id: row.get(0)?,
        target_kind: row.get(1)?,
        target_id: row.get(2)?,
        target_name: row.get(3)?,
        title: row.get(4)?,
        body: row.get(5)?,
        status: row.get(6)?,
        author,
        author_kind,
        anchor,
        change_id: row.get(8)?,
        resolved_by: row.get(9)?,
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
        plan_id: row.get(14)?,
        patch_id: row.get(15)?,
    })
}

/// Maps one annotation reply row (columns in canonical order) to the model.
pub(crate) fn annotation_reply_from_row(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<AnnotationReply> {
    Ok(AnnotationReply {
        id: row.get(0)?,
        annotation_id: row.get(1)?,
        author: row.get(2)?,
        body: row.get(3)?,
        status: row.get(4)?,
        change_id: row.get(5)?,
        created_at: row.get(6)?,
    })
}
