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

/// Maps one `symbol_breadcrumbs` row in the shared column order.
pub(crate) fn map_symbol_breadcrumb(row: &rusqlite::Row<'_>) -> rusqlite::Result<SymbolBreadcrumb> {
    Ok(SymbolBreadcrumb {
        root: row.get(0)?,
        scope_id: row.get(1)?,
        symbol: row.get(2)?,
        def_file: row.get(3)?,
        def_line: row.get::<_, i64>(4)? as usize,
        visibility: row.get(5)?,
        kind: row.get(6)?,
        caller_file: row.get(7)?,
        caller_scope_id: row.get(8)?,
        caller_root: row.get(9)?,
        caller_line: row.get::<_, Option<i64>>(10)?.map(|line| line as usize),
        caller_name: row.get(11)?,
        caller_id: row.get(12)?,
        preview: row.get(13)?,
        detail: row.get(14)?,
        untrusted_boundary: row.get::<_, i64>(15)? != 0,
        boundary_kind: row.get(16)?,
    })
}
