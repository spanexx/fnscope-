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

/// A project row without its full graph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectSummary {
    /// Canonical project root, also the store key.
    pub root: String,
    /// Relative root shown by the UI.
    pub display_root: String,
    /// Human-readable project label.
    pub label: String,
    /// Optional project note.
    pub note: String,
    /// Scan instant recorded in the manifest.
    pub generated_at: String,
    /// Number of functions in the stored graph.
    pub function_count: usize,
    /// Number of distinct source files.
    pub file_count: usize,
    /// Monotonic revision, bumped only when the graph changed.
    pub revision: i64,
    /// Last write instant for this row.
    pub updated_at: String,
}

/// One rescan that changed at least one function, the head of the change ledger.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphChangeEvent {
    /// Stable `gce_<hex>` identity.
    pub id: String,
    /// Owning project row, rendered as text for the API.
    pub project_id: String,
    /// Project revision this event belongs to.
    pub revision: i64,
    /// Trigger that produced the rescan, e.g. `manual` or `watcher`.
    pub source: String,
    /// JSON array of distinct changed file paths.
    pub changed_paths_json: String,
    /// Number of `added` rows in this event.
    pub added_count: i64,
    /// Number of `modified` rows in this event.
    pub modified_count: i64,
    /// Number of `removed` rows in this event.
    pub removed_count: i64,
    /// Number of `moved` rows in this event.
    pub moved_count: i64,
    /// Number of `formatted` rows in this event.
    pub formatted_count: i64,
    /// Creation instant.
    pub created_at: String,
}

/// One classified function inside a [`GraphChangeEvent`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphFunctionChange {
    /// Stable `gfc_<hex>` identity.
    pub id: String,
    /// Owning event.
    pub event_id: String,
    /// Owning project row, rendered as text for the API.
    pub project_id: String,
    /// Project revision this row belongs to.
    pub revision: i64,
    /// Stable function id: the new id, or the old id for a removal.
    pub function_id: String,
    /// Function name at the time of the change.
    pub function_name: String,
    /// File path at the time of the change.
    pub file_path: String,
    /// `added`, `modified`, `removed`, `moved` or `formatted`.
    pub change_kind: String,
    /// Source lines inserted by this change.
    pub added_lines: i64,
    /// Source lines deleted by this change.
    pub removed_lines: i64,
    /// Bounded unified diff, or `None` when the source text did not change.
    pub diff_text: Option<String>,
    /// AST hash stored before the change, when the function already existed.
    pub prev_ast_hash: Option<String>,
    /// AST hash stored after the change, when the function still exists.
    pub next_ast_hash: Option<String>,
    /// JSON `{"added":[…],"removed":[…]}` of step ids, when steps changed.
    pub changed_step_ids_json: Option<String>,
    /// Review instant; `None` until a user marks the row reviewed.
    pub reviewed_at: Option<String>,
    /// Creation instant.
    pub created_at: String,
}

/// Outcome of one graph upsert, including the per-kind change counts the UI needs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GraphChangeSummary {
    /// Project row id, rendered as text for the API.
    pub project_id: String,
    /// Revision after the upsert; unchanged on a no-op rescan.
    pub revision: i64,
    /// Number of functions in the new graph.
    pub function_count: usize,
    /// Number of distinct source files in the new graph.
    pub file_count: usize,
    /// Functions that appeared.
    pub added: usize,
    /// Functions whose AST hash changed.
    pub modified: usize,
    /// Functions that disappeared.
    pub removed: usize,
    /// Functions that kept their name and AST hash but changed file.
    pub moved: usize,
    /// Functions whose source text changed while the AST hash stayed equal.
    pub formatted: usize,
    /// True when the rescan matched the stored graph and wrote nothing.
    pub unchanged: bool,
    /// Ledger event created for this upsert, absent on a no-op or an empty graph.
    pub event_id: Option<String>,
    /// Ids of the added rows.
    pub added_ids: Vec<String>,
    /// Ids of the modified rows.
    pub modified_ids: Vec<String>,
    /// Ids of the removed rows.
    pub removed_ids: Vec<String>,
    /// Ids of the moved rows.
    pub moved_ids: Vec<String>,
    /// Ids of the formatted rows.
    pub formatted_ids: Vec<String>,
    /// Distinct changed file paths, sorted.
    pub changed_paths: Vec<String>,
}
