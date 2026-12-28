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

/// Maps one `watcher_profiles` row in the shared column order.
pub(crate) fn map_watcher_profile(row: &rusqlite::Row<'_>) -> rusqlite::Result<WatcherProfile> {
    Ok(WatcherProfile {
        id: row.get(0)?,
        name: row.get(1)?,
        enabled: row.get::<_, i64>(2)? != 0,
        engine_id: row.get(3)?,
        model: row.get(4)?,
        thinking: row.get(5)?,
        instructions: row.get(6)?,
        allowed_tools_json: row.get(7)?,
        mode: row.get(8)?,
        countdown_seconds: row.get(9)?,
        presence_aware: row.get::<_, i64>(10)? != 0,
        max_consecutive_turns: row.get(11)?,
        session_policy: row.get(12)?,
        created_at: row.get(13)?,
        updated_at: row.get(14)?,
    })
}

/// Maps one `watcher_scope_state` row in the shared column order.
pub(crate) fn map_watcher_scope_state(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<WatcherScopeState> {
    Ok(WatcherScopeState {
        project_scope_id: row.get(0)?,
        watcher_id: row.get(1)?,
        enabled: row.get::<_, i64>(2)? != 0,
        last_session_id: row.get(3)?,
        consecutive_turns: row.get(4)?,
        last_finding: row.get(5)?,
        updated_at: row.get(6)?,
    })
}
