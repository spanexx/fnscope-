//! One local SQLite store for every scanned project.
//!
//! The store keeps the authoritative function graph in normalized tables and
//! removes the need to create a `.fnscope` directory inside each repository.
//! Callers hand it a canonical project root; there is no per-project file path.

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

/// Schema revision for the normalized store.
pub const STORE_SCHEMA_VERSION: i64 = 42;

/// Owner key of the human's primary assistant session in a project.
pub const MAIN_SESSION_OWNER: &str = "main";

/// Default file name inside the per-user data directory.
const DB_FILE: &str = "fnscope.db";

mod api_workbench_types;
mod store;
pub use api_workbench_types::*;
pub use store::api_workbench::*;
pub use store::clock::*;
pub use store::durability::*;
pub use store::durability_journal::*;
pub use store::global_skills::{EffectiveSkill, EffectiveSkills, SkillConflict};
pub use store::host_capabilities::{
    HostCapabilityAudit, HostCapabilityAuthorization, HostCapabilityPolicy,
    HOST_CAPABILITY_ACCESSIBILITY, HOST_CAPABILITY_INPUT_INJECTION, HOST_CAPABILITY_SCREEN_CAPTURE,
};
pub use store::models_graph::*;
pub use store::models_schema::*;
pub use store::models_sessions::*;
pub use store::orchestrator_threads::*;
pub use store::paths::*;
pub use store::reclaim::{DatabaseSpace, DEFAULT_COMPACT_MIN_FREE_BYTES};
pub use store::retention::{RetentionPolicy, RetentionReport};
pub use store::skill_promotions::SkillPromotion;
pub use store::source_control::{
    GraphChangeEvent, GraphChangeSummary, GraphFunctionChange, SourceControlArtifactChange,
};
pub use store::watcher_claims::*;
pub use store::worker_leases::{WorkerAssignment, WorkerLease, WorkerSkillSnapshot};
pub use store::worker_profiles::{
    WorkerProfile, BUILTIN_WORKER_IMPLEMENT, BUILTIN_WORKER_RESEARCH, BUILTIN_WORKER_REVIEW,
    DEFAULT_MAX_CONCURRENT_WORKERS,
};
pub use store::AssistantCompaction;
pub(crate) use store::*;

/// Monotonic suffix so change-ledger ids stay unique within one transaction.
static GRAPH_CHANGE_ID_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Builds a locally unique `gce_<hex>` / `gfc_<hex>` id.
fn new_graph_change_id(prefix: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let counter = GRAPH_CHANGE_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}_{nanos:032x}{counter:04x}")
}

/// SQLite-backed project and enrichment store.
pub struct Store {
    path: PathBuf,
    connection: Mutex<Connection>,
}

impl Store {
    /// Opens or creates the store at `path` and applies the schema.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .with_context(|| format!("creating store directory {}", parent.display()))?;
            }
        }
        let connection =
            Connection::open(&path).with_context(|| format!("opening store {}", path.display()))?;
        connection.busy_timeout(Duration::from_secs(5))?;
        store::reclaim::initialize_auto_vacuum(&connection)?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        connection.pragma_update(None, "foreign_keys", "ON")?;
        let store = Self {
            path,
            connection: Mutex::new(connection),
        };
        store.migrate()?;
        store.seed_builtin_worker_profiles()?;
        let _ = store.apply_retention();
        store.prune_durability_journal()?;
        Ok(store)
    }

    /// Opens the default per-user store, honouring `FNSCOPE_DB`.
    pub fn open_default() -> Result<Self> {
        Self::open(default_path())
    }

    /// Absolute path of the database file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.connection
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn purity_text(purity: Purity) -> &'static str {
    match purity {
        Purity::Pure => "pure",
        Purity::SideEffect => "side-effect",
    }
}

fn parse_purity(value: &str) -> Result<Purity> {
    match value {
        "pure" => Ok(Purity::Pure),
        "side-effect" => Ok(Purity::SideEffect),
        other => bail!("unknown purity {other:?} in store"),
    }
}

fn step_kind_text(kind: StepKind) -> &'static str {
    match kind {
        StepKind::Call => "call",
        StepKind::Branch => "branch",
        StepKind::Transform => "transform",
        StepKind::Return => "return",
    }
}

fn parse_step_kind(value: &str) -> Result<StepKind> {
    match value {
        "call" => Ok(StepKind::Call),
        "branch" => Ok(StepKind::Branch),
        "transform" => Ok(StepKind::Transform),
        "return" => Ok(StepKind::Return),
        other => bail!("unknown step kind {other:?} in store"),
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod schema_thirty_tests {
    use super::*;
    use fnscope_model::{AnnotationAnchor, AnnotationLineRange, FnGraph};

    #[test]
    fn schema_thirty_adds_annotation_columns_and_round_trips_anchors() {
        let dir = std::env::temp_dir().join(format!(
            "fnscope-store-annotation-anchor-v30-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let root = dir.join("project");
        fs::create_dir_all(&root).expect("project dir");
        let db = root.join("fnscope.db");
        {
            let connection = Connection::open(&db).expect("seed old db");
            connection
                .execute_batch(
                    "CREATE TABLE annotations (
                        project_id INTEGER NOT NULL,
                        id TEXT NOT NULL,
                        target_kind TEXT NOT NULL,
                        target_id TEXT NOT NULL,
                        target_name TEXT,
                        title TEXT NOT NULL,
                        body TEXT NOT NULL,
                        status TEXT NOT NULL DEFAULT 'open',
                        author TEXT NOT NULL DEFAULT 'user',
                        change_id TEXT,
                        resolved_by TEXT,
                        created_at TEXT NOT NULL,
                        updated_at TEXT NOT NULL,
                        PRIMARY KEY (project_id, id)
                    );",
                )
                .expect("old annotations table");
        }
        let store = Store::open(&db).expect("open migrates schema 30");
        let columns: Vec<String> = store
            .lock()
            .prepare("PRAGMA table_info(annotations)")
            .expect("table info")
            .query_map([], |row| row.get::<_, String>(1))
            .expect("columns")
            .collect::<rusqlite::Result<Vec<_>>>()
            .expect("collect");
        assert!(columns.iter().any(|name| name == "author_kind"));
        assert!(columns.iter().any(|name| name == "anchor_json"));

        store
            .upsert_graph(
                &root,
                "proj",
                "Proj",
                "",
                &FnGraph {
                    tool: "fnscope".to_owned(),
                    schema_version: "1.0.0".to_owned(),
                    generated_at: "2026-12-27T00:00:00Z".to_owned(),
                    root_dir: ".".to_owned(),
                    functions: Vec::new(),
                },
            )
            .expect("register project");
        let created = store
            .create_annotation_note(
                &root,
                &Annotation {
                    target_kind: "draft".to_owned(),
                    target_id: "dfn_load".to_owned(),
                    target_name: Some("loadWallet".to_owned()),
                    title: "Dangling draft edge".to_owned(),
                    body: "Issue key: draft-edge-dangling:dfn_load:fse_bad".to_owned(),
                    anchor: Some(AnnotationAnchor {
                        after_step: Some("stp_1".to_owned()),
                        field: Some("ownerId".to_owned()),
                        line_range: Some(AnnotationLineRange { start: 10, end: 14 }),
                    }),
                    ..Annotation::default()
                },
            )
            .expect("agent note");
        assert_eq!(created.author, "agent");
        assert_eq!(created.author_kind, "agent");

        // A second project-level note without an anchor is valid too.
        let project_note = store
            .create_annotation_note(
                &root,
                &Annotation {
                    target_kind: "project".to_owned(),
                    target_id: "scope_demo".to_owned(),
                    title: "Unreviewed graph changes".to_owned(),
                    body: "Issue key: graph-unreviewed".to_owned(),
                    ..Annotation::default()
                },
            )
            .expect("project note");
        assert!(project_note.anchor.is_none());

        // Invalid line ranges are rejected before insert.
        assert!(store
            .create_annotation_note(
                &root,
                &Annotation {
                    target_kind: "schema".to_owned(),
                    target_id: "sch_a".to_owned(),
                    title: "Bad range".to_owned(),
                    body: "Bad range body".to_owned(),
                    anchor: Some(AnnotationAnchor {
                        line_range: Some(AnnotationLineRange { start: 5, end: 2 }),
                        ..AnnotationAnchor::default()
                    }),
                    ..Annotation::default()
                },
            )
            .is_err());

        drop(store);
        let reopened = Store::open(&db).expect("reopen store");
        let loaded = reopened
            .get_annotation(&root, &created.id)
            .expect("read annotation")
            .expect("annotation exists");
        assert_eq!(loaded.author_kind, "agent");
        let anchor = loaded.anchor.expect("anchor kept");
        assert_eq!(anchor.after_step.as_deref(), Some("stp_1"));
        assert_eq!(anchor.field.as_deref(), Some("ownerId"));
        assert_eq!(
            anchor.line_range,
            Some(AnnotationLineRange { start: 10, end: 14 })
        );
        let listed = reopened
            .list_annotations(&root, Some("active"))
            .expect("list active");
        assert_eq!(listed.len(), 2);
        assert!(listed
            .iter()
            .any(|row| row.id == project_note.id && row.target_kind == "project"));
        let _ = fs::remove_dir_all(&dir);
    }
}
