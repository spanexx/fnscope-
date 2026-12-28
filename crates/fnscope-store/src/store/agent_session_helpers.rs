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

/// Maps one `agent_scopes` row in the shared column order.
pub(crate) fn map_agent_scope(row: &rusqlite::Row<'_>) -> rusqlite::Result<AgentScope> {
    Ok(AgentScope {
        id: row.get(0)?,
        session_id: row.get(1)?,
        assistant_seq: row.get(2)?,
        parent_scope_id: row.get(3)?,
        mode: row.get(4)?,
        status: row.get(5)?,
        title: row.get(6)?,
        opened_at: row.get(7)?,
        sealed_at: row.get(8)?,
        seal_reason: row.get(9)?,
    })
}

/// Maps one `agent_sessions` row in the shared column order.
pub(crate) fn map_agent_session(row: &rusqlite::Row<'_>) -> rusqlite::Result<AgentSession> {
    Ok(AgentSession {
        id: row.get(0)?,
        project_scope_id: row.get(1)?,
        session_kind: row.get(2)?,
        parent_session_id: row.get(3)?,
        parent_action_id: row.get(4)?,
        owner_key: row.get(5)?,
        engine_id: row.get(6)?,
        external_session_id: row.get(7)?,
        event_scope_id: row.get(8)?,
        label: row.get(9)?,
        interaction_mode: row.get(10)?,
        model: row.get(11)?,
        thinking: row.get(12)?,
        status: row.get(13)?,
        created_at: row.get(14)?,
        updated_at: row.get(15)?,
    })
}

/// Maps one `engine_sessions` row in the shared column order.
pub(crate) fn map_engine_session(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<EngineSessionBinding> {
    Ok(EngineSessionBinding {
        engine_id: row.get(0)?,
        assistant_session_id: row.get(1)?,
        external_session_id: row.get(2)?,
        directory: row.get(3)?,
        created_at: row.get(4)?,
        updated_at: row.get(5)?,
    })
}

/// Maps one `agent_events` row in the shared column order.
pub(crate) fn map_agent_event(row: &rusqlite::Row<'_>) -> rusqlite::Result<AgentEvent> {
    Ok(AgentEvent {
        id: row.get(0)?,
        scope_id: row.get(1)?,
        seq: row.get(2)?,
        kind: row.get(3)?,
        call_id: row.get(4)?,
        payload_json: row.get(5)?,
        created_at: row.get(6)?,
    })
}
