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

/// Result of a create that can collide on a caller-supplied schema id.
#[derive(Clone, Debug, PartialEq)]
pub enum CreateSchemaOutcome {
    /// The schema was written and ids were returned.
    Created(SchemaRecord),
    /// The project already has a schema with this id; nothing changed.
    Duplicate,
}

/// Result of a create that can collide on a caller-supplied draft id.
#[derive(Clone, Debug, PartialEq)]
pub enum CreateDraftOutcome {
    /// The draft was written and ids were returned.
    Created(DraftFnRecord),
    /// The project already has a draft with this id; nothing changed.
    Duplicate,
}

/// Result of a draft delete, which never blocks on edges.
#[derive(Clone, Debug, PartialEq)]
pub enum DeleteDraftOutcome {
    /// The draft and all child rows were removed.
    Deleted(DraftFnRecord),
    /// The project has no such draft.
    NotFound,
}

/// Result of a delete that may be blocked by another schema's relation or a draft edge.
#[derive(Clone, Debug, PartialEq)]
pub enum DeleteSchemaOutcome {
    /// The schema and its child rows were removed.
    Deleted(SchemaRecord),
    /// The project has no such schema.
    NotFound,
    /// Other schemas or drafts still target this one; nothing changed.
    Referenced {
        /// Schemas holding a relation that targets the deleted schema.
        schemas: Vec<SchemaReferrer>,
        /// Draft functions holding an edge that targets the deleted schema.
        drafts: Vec<DraftSchemaReferrer>,
    },
}

/// One schema that points at the schema a delete tried to remove.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemaReferrer {
    /// Id of the schema holding the relation.
    pub schema_id: String,
    /// Display name of that schema.
    pub name: String,
    /// Relation ids inside that schema that target the deleted schema.
    pub relation_ids: Vec<String>,
}

/// One draft function that points at the schema a delete tried to remove.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftSchemaReferrer {
    /// Id of the draft holding the edge.
    pub fn_id: String,
    /// Display name of that draft.
    pub name: String,
    /// Edge ids inside that draft that target the deleted schema.
    pub edge_ids: Vec<String>,
}
