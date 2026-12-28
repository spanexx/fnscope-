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
pub const STORE_SCHEMA_VERSION: i64 = 31;

/// Owner key of the human's primary assistant session in a project.
pub const MAIN_SESSION_OWNER: &str = "main";

/// Default file name inside the per-user data directory.
const DB_FILE: &str = "fnscope.db";

mod store;
pub(crate) use store::*;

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

/// One continuous assistant conversation per canonical project and owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssistantSession {
    /// Stable `as_<hex>` identity.
    pub id: String,
    /// Canonical project root; unique together with `owner_key`.
    pub scope_id: String,
    /// `main` for the human thread, or `watcher:<id>` for a watcher session.
    pub owner_key: String,
    /// Deterministic index JSON; cleared by Clear Working Focus.
    pub culture_notes: String,
    /// `deterministic` or `llm`.
    pub compaction_mode: String,
    /// Prompt budget: 16000, 50000 or 200000 tokens.
    pub token_ceiling: i64,
    /// Newest message seq at the last Clear Working Focus.
    pub focus_seq: i64,
    /// Creation instant.
    pub created_at: String,
    /// Last write instant.
    pub updated_at: String,
}

/// One archived assistant turn; `seq` is its monotonic `m<N>` identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssistantMessage {
    /// Stable `am_<hex>` identity.
    pub id: String,
    /// Owning session.
    pub session_id: String,
    /// Monotonic per session, rendered as `m<seq>`.
    pub seq: i64,
    /// `user` or `assistant`.
    pub role: String,
    /// Prose text; actions are kept separately.
    pub content: String,
    /// streaming | awaiting_confirmation | complete | interrupted.
    pub status: String,
    /// Raw validated action envelopes, never part of prompt text.
    pub actions_json: Option<String>,
    /// User message that caused this assistant turn.
    pub source_msg_id: Option<String>,
    /// Creation instant.
    pub created_at: String,
    /// Message this user turn replies to, when any.
    pub reply_to_seq: Option<i64>,
    /// Short excerpt of the replied-to message, frozen at send time.
    pub reply_snippet: Option<String>,
    /// Engine-reported model id for this turn, when one was captured.
    pub model: Option<String>,
    /// Token usage JSON for this turn, when the engine reported it.
    pub usage_json: Option<String>,
    /// Wall time the engine spent on this turn in milliseconds.
    pub duration_ms: Option<i64>,
    /// Who authored the turn when not the human, e.g. `watcher:<profile_id>`.
    pub origin: Option<String>,
}

/// One session in a project's session tree: the main assistant, a sub-agent or a watcher.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentSession {
    /// Stable `fs_<hex>` identity; generated when the caller leaves it empty.
    pub id: String,
    /// Canonical project root that owns this session.
    pub project_scope_id: String,
    /// `main`, `subagent` or `watcher`.
    pub session_kind: String,
    /// Parent session for a delegated child.
    pub parent_session_id: Option<String>,
    /// Tool call that spawned a child session.
    pub parent_action_id: Option<String>,
    /// Stable owner key such as `watcher:<profile_id>`; repeats upsert this row.
    pub owner_key: Option<String>,
    /// Engine that runs the session, e.g. `opencode`, `codex` or `builtin`.
    pub engine_id: String,
    /// Engine-owned session id, when the engine reports one.
    pub external_session_id: Option<String>,
    /// Execution scope id (`s4` or `s2.1`) whose events belong to this session.
    pub event_scope_id: String,
    /// Human-readable label shown in the drawer.
    pub label: String,
    /// `interactive`, `read_only` or `supervised`.
    pub interaction_mode: String,
    /// Model id used for the session, when known.
    pub model: Option<String>,
    /// Thinking level used for the session, when known.
    pub thinking: Option<String>,
    /// `running`, `idle`, `completed`, `failed` or `cancelled`.
    pub status: String,
    /// Creation instant.
    pub created_at: String,
    /// Last write instant.
    pub updated_at: String,
}

/// One durable server-owned assistant turn owned by a conversation key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnRecord {
    /// Stable `trn_<hex>` identity.
    pub id: String,
    /// Canonical project root that owns the conversation.
    pub project_scope_id: String,
    /// Conversation owner key (`main`, `watcher:<id>`, ...).
    pub owner_key: String,
    /// Human or watcher origin stamp, when non-human.
    pub origin: Option<String>,
    /// `human`, `watcher` or `system`.
    pub owner_kind: String,
    /// `queued`, `running`, `completed`, `interrupted`, `failed` or `cancelled`.
    pub status: String,
    /// Creation instant.
    pub queued_at: String,
    /// Start instant once running.
    pub started_at: Option<String>,
    /// Finish instant once terminal.
    pub finished_at: Option<String>,
    /// Assistant conversation bound when the turn archived its messages.
    pub assistant_session_id: Option<String>,
    /// Archived user message seq, when bound.
    pub user_seq: Option<i64>,
    /// Archived assistant message seq, when bound.
    pub assistant_seq: Option<i64>,
    /// Execution scope id (`s<seq>`), when bound.
    pub scope_id: Option<String>,
    /// Failure or cancellation explanation, when any.
    pub error: Option<String>,
    /// Last write instant.
    pub updated_at: String,
}

/// One durable pending human input waiting to become a session turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionInboxItem {
    /// Stable `inb_<hex>` identity.
    pub id: String,
    /// Owning assistant session.
    pub assistant_session_id: String,
    /// Canonical project root for human-priority checks.
    pub project_scope_id: String,
    /// Conversation owner key (`main`).
    pub owner_key: String,
    /// Monotonic per session enqueue order.
    pub seq: i64,
    /// `queue` (wait for idle) or `steer` (next safe boundary).
    pub delivery: String,
    /// User-visible pending prompt text.
    pub text: String,
    /// Full serialized `AssistantRequest` payload for delivery.
    pub request_json: String,
    /// Creation instant.
    pub created_at: String,
    /// Last write instant.
    pub updated_at: String,
}

/// One Execution Scope: a durable `s<assistantSeq>` or child `s<parent>.<k>` record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentScope {
    /// Durable scope id.
    pub id: String,
    /// Owning assistant session.
    pub session_id: String,
    /// Assistant message seq this scope belongs to.
    pub assistant_seq: i64,
    /// Parent scope for a delegated child; null for a primary turn.
    pub parent_scope_id: Option<String>,
    /// `plan`, `build` or `orchestrator`.
    pub mode: String,
    /// `open`, `awaiting_approval` or `sealed`.
    pub status: String,
    /// Header title.
    pub title: String,
    /// Creation instant.
    pub opened_at: String,
    /// Seal instant, when sealed.
    pub sealed_at: Option<String>,
    /// `final`, `stuck`, `interrupted` or `cancelled`.
    pub seal_reason: Option<String>,
}

/// One append-only event inside a scope, monotonic per scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentEvent {
    /// Stable `ae_<hex>` identity.
    pub id: String,
    /// Owning scope.
    pub scope_id: String,
    /// Monotonic per scope, rendered as `e<seq>`.
    pub seq: i64,
    /// Event kind, e.g. `Observation`.
    pub kind: String,
    /// Tool call this event belongs to, when any.
    pub call_id: Option<String>,
    /// Event payload JSON.
    pub payload_json: String,
    /// Creation instant.
    pub created_at: String,
}

/// One durable engine-session binding for a fnscope conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineSessionBinding {
    /// Engine id, e.g. `opencode`, `codex` or `builtin`.
    pub engine_id: String,
    /// fnscope assistant session id.
    pub assistant_session_id: String,
    /// Engine-owned external session id.
    pub external_session_id: String,
    /// Working directory the engine session was bound to.
    pub directory: String,
    /// Creation instant.
    pub created_at: String,
    /// Last overwrite instant.
    pub updated_at: String,
}

/// One append-only diagnostic trace entry for a scope, monotonic per scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentTrace {
    /// Owning execution scope.
    pub scope_id: String,
    /// Monotonic per scope.
    pub seq: i64,
    /// Trace stage, e.g. `sidecar.spawn`, `poll`, `mcp.call`.
    pub stage: String,
    /// Human-readable one-line detail.
    pub message: String,
    /// Optional structured detail JSON.
    pub data_json: Option<String>,
    /// Creation instant.
    pub created_at: String,
}

/// One saved watcher configuration, shared by every project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatcherProfile {
    /// Stable `wat_<hex>` identity; generated when the caller leaves it empty.
    pub id: String,
    /// Human-readable profile name.
    pub name: String,
    /// Whether the profile may be enabled.
    pub enabled: bool,
    /// Engine that runs the watcher session.
    pub engine_id: String,
    /// Model id, when the engine needs one.
    pub model: Option<String>,
    /// Thinking level, when the engine supports it.
    pub thinking: Option<String>,
    /// Standing instructions prepended to every watcher turn.
    pub instructions: String,
    /// JSON array of tool names the watcher may use.
    pub allowed_tools_json: String,
    /// `nudge`, `auto_continue` or `audit_only`.
    pub mode: String,
    /// Seconds between automatic checks; stored now, used by the countdown item.
    pub countdown_seconds: i64,
    /// Whether checks pause while the user is active.
    pub presence_aware: bool,
    /// Cap on consecutive watcher turns before it yields.
    pub max_consecutive_turns: i64,
    /// `persistent` keeps one session until the UI resets it.
    pub session_policy: String,
    /// Creation instant.
    pub created_at: String,
    /// Last write instant.
    pub updated_at: String,
}

/// One watcher's state inside a project scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatcherScopeState {
    /// Canonical project root that owns this state.
    pub project_scope_id: String,
    /// Watcher profile this state belongs to.
    pub watcher_id: String,
    /// Whether the watcher is enabled for this project.
    pub enabled: bool,
    /// Mapped persistent `agent_sessions` row, when one exists.
    pub last_session_id: Option<String>,
    /// Consecutive watcher turns since the last user turn.
    pub consecutive_turns: i64,
    /// Last finding key the watcher reported, for the supervisor strip.
    pub last_finding: Option<String>,
    /// Last write instant.
    pub updated_at: String,
}

/// One watcher finding for a project scope, open until resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenFinding {
    /// Canonical project root that owns this finding.
    pub project_scope_id: String,
    /// Watcher profile that produced it.
    pub watcher_id: String,
    /// Stable key used to upsert the same finding across runs.
    pub finding_key: String,
    /// `info`, `warning` or `error`.
    pub severity: String,
    /// One-line title.
    pub title: String,
    /// Longer explanation.
    pub detail: String,
    /// Creation instant, kept across upserts.
    pub created_at: String,
    /// Resolution instant; `None` while the finding is open.
    pub resolved_at: Option<String>,
}

/// Renders a message seq as the archived `m<N>` reference.
pub fn message_ref(seq: i64) -> String {
    format!("m{seq}")
}

/// One `session.recall` lookup: exactly one of ids, a range, or a text query.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecallQuery {
    /// `m<N>` refs to fetch with `radius` turns either side.
    pub ids: Vec<String>,
    /// Extra turns either side of each id; clamped to 0..=10.
    pub radius: usize,
    /// Inclusive range start as `m<N>`.
    pub from: Option<String>,
    /// Inclusive range end as `m<N>`.
    pub to: Option<String>,
    /// Case-insensitive content substring.
    pub query: Option<String>,
    /// Row cap for a text query; clamped to 1..=50.
    pub limit: Option<usize>,
    /// Include `actions_json` in the returned payload.
    pub include_actions: bool,
}

/// Parses an archived `m<N>` ref; anything else is ignored instead of failing the turn.
pub fn parse_message_ref(value: &str) -> Option<i64> {
    let digits = value.strip_prefix('m')?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse::<i64>().ok().filter(|seq| *seq > 0)
}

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
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        connection.pragma_update(None, "foreign_keys", "ON")?;
        let store = Self {
            path,
            connection: Mutex::new(connection),
        };
        store.migrate()?;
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

    /// Creates every table and records the schema revision.
    fn migrate(&self) -> Result<()> {
        let connection = self.lock();
        connection.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS meta (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS projects (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                root TEXT NOT NULL UNIQUE,
                display_root TEXT NOT NULL,
                label TEXT NOT NULL DEFAULT '',
                note TEXT NOT NULL DEFAULT '',
                tool TEXT NOT NULL,
                schema_version TEXT NOT NULL,
                generated_at TEXT NOT NULL,
                function_count INTEGER NOT NULL,
                file_count INTEGER NOT NULL,
                revision INTEGER NOT NULL DEFAULT 1,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS functions (
                project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                id TEXT NOT NULL,
                position INTEGER NOT NULL,
                name TEXT NOT NULL,
                module TEXT NOT NULL,
                class_name TEXT,
                file_path TEXT NOT NULL,
                line INTEGER NOT NULL,
                ast_hash TEXT NOT NULL,
                version TEXT NOT NULL,
                runtime TEXT NOT NULL,
                purity TEXT NOT NULL,
                timeout_ms INTEGER NOT NULL,
                description TEXT NOT NULL,
                source_code TEXT NOT NULL,
                returns_type TEXT NOT NULL,
                permissions_json TEXT NOT NULL,
                tags_json TEXT NOT NULL,
                PRIMARY KEY (project_id, id)
            );
            CREATE TABLE IF NOT EXISTS parameters (
                project_id INTEGER NOT NULL,
                function_id TEXT NOT NULL,
                position INTEGER NOT NULL,
                name TEXT NOT NULL,
                input_id TEXT NOT NULL DEFAULT '',
                type TEXT NOT NULL,
                required INTEGER NOT NULL,
                default_json TEXT,
                description TEXT NOT NULL,
                PRIMARY KEY (project_id, function_id, position)
            );
            CREATE TABLE IF NOT EXISTS steps (
                project_id INTEGER NOT NULL,
                function_id TEXT NOT NULL,
                position INTEGER NOT NULL,
                id TEXT NOT NULL,
                kind TEXT NOT NULL,
                calls_fn_id TEXT,
                title TEXT NOT NULL,
                code TEXT NOT NULL,
                inputs_json TEXT NOT NULL,
                input_ids_json TEXT NOT NULL DEFAULT '[]',
                output TEXT NOT NULL,
                detail TEXT NOT NULL,
                line INTEGER,
                end_line INTEGER,
                code_hash TEXT,
                PRIMARY KEY (project_id, function_id, position)
            );
            CREATE TABLE IF NOT EXISTS callers (
                project_id INTEGER NOT NULL,
                function_id TEXT NOT NULL,
                position INTEGER NOT NULL,
                fn_id TEXT,
                name TEXT NOT NULL,
                module TEXT NOT NULL,
                call_site TEXT NOT NULL,
                PRIMARY KEY (project_id, function_id, position)
            );
            CREATE TABLE IF NOT EXISTS errors (
                project_id INTEGER NOT NULL,
                function_id TEXT NOT NULL,
                position INTEGER NOT NULL,
                code TEXT NOT NULL,
                status INTEGER,
                "when" TEXT NOT NULL,
                PRIMARY KEY (project_id, function_id, position)
            );
            CREATE TABLE IF NOT EXISTS return_fields (
                project_id INTEGER NOT NULL,
                function_id TEXT NOT NULL,
                position INTEGER NOT NULL,
                name TEXT NOT NULL,
                type TEXT NOT NULL,
                PRIMARY KEY (project_id, function_id, position)
            );
            CREATE TABLE IF NOT EXISTS blueprints (
                project_id INTEGER PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
                name TEXT NOT NULL,
                language TEXT NOT NULL,
                framework TEXT,
                database TEXT,
                notes TEXT,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS schemas (
                project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                id TEXT NOT NULL,
                position INTEGER NOT NULL,
                name TEXT NOT NULL,
                description TEXT,
                origin TEXT NOT NULL DEFAULT 'authored',
                source_file TEXT,
                updated_at TEXT NOT NULL,
                PRIMARY KEY (project_id, id)
            );
            CREATE TABLE IF NOT EXISTS schema_fields (
                project_id INTEGER NOT NULL,
                schema_id TEXT NOT NULL,
                id TEXT NOT NULL,
                position INTEGER NOT NULL,
                name TEXT NOT NULL,
                field_type TEXT NOT NULL,
                required INTEGER NOT NULL,
                constraints_json TEXT NOT NULL DEFAULT '{}',
                PRIMARY KEY (project_id, schema_id, id)
            );
            CREATE TABLE IF NOT EXISTS schema_relations (
                project_id INTEGER NOT NULL,
                schema_id TEXT NOT NULL,
                id TEXT NOT NULL,
                position INTEGER NOT NULL,
                kind TEXT NOT NULL,
                target_schema_id TEXT NOT NULL,
                source_field TEXT,
                label TEXT,
                PRIMARY KEY (project_id, schema_id, id)
            );
            CREATE TABLE IF NOT EXISTS function_schema_links (
                project_id INTEGER NOT NULL,
                fn_id TEXT NOT NULL,
                schema_id TEXT NOT NULL,
                kind TEXT NOT NULL,
                PRIMARY KEY (project_id, fn_id, schema_id, kind)
            );
            CREATE TABLE IF NOT EXISTS draft_functions (
                project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                id TEXT NOT NULL,
                position INTEGER NOT NULL,
                kind TEXT NOT NULL,
                name TEXT NOT NULL,
                module TEXT,
                description TEXT,
                returns TEXT NOT NULL,
                errors_json TEXT NOT NULL DEFAULT '[]',
                updated_at TEXT NOT NULL,
                PRIMARY KEY (project_id, id)
            );
            CREATE TABLE IF NOT EXISTS draft_fn_inputs (
                project_id INTEGER NOT NULL,
                fn_id TEXT NOT NULL,
                id TEXT NOT NULL,
                position INTEGER NOT NULL,
                name TEXT NOT NULL,
                field_type TEXT NOT NULL,
                required INTEGER NOT NULL,
                default_value TEXT,
                PRIMARY KEY (project_id, fn_id, id)
            );
            CREATE TABLE IF NOT EXISTS draft_fn_steps (
                project_id INTEGER NOT NULL,
                fn_id TEXT NOT NULL,
                id TEXT NOT NULL,
                position INTEGER NOT NULL,
                title TEXT NOT NULL,
                detail TEXT NOT NULL,
                code TEXT NOT NULL DEFAULT '',
                language TEXT NOT NULL DEFAULT '',
                PRIMARY KEY (project_id, fn_id, id)
            );
            CREATE TABLE IF NOT EXISTS fn_schema_edges (
                project_id INTEGER NOT NULL,
                fn_id TEXT NOT NULL,
                id TEXT NOT NULL,
                position INTEGER NOT NULL,
                target_kind TEXT NOT NULL DEFAULT 'schema',
                target_id TEXT NOT NULL DEFAULT '',
                target_schema_id TEXT NOT NULL DEFAULT '',
                kind TEXT NOT NULL,
                label TEXT,
                PRIMARY KEY (project_id, fn_id, id)
            );
            CREATE TABLE IF NOT EXISTS enrich_cache (
                ast_hash TEXT PRIMARY KEY,
                description TEXT,
                step_titles_json TEXT NOT NULL,
                step_details_json TEXT NOT NULL,
                defaults_json TEXT NOT NULL,
                tags_json TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS assistant_sessions (
                id TEXT PRIMARY KEY,
                scope_id TEXT NOT NULL,
                owner_key TEXT NOT NULL DEFAULT 'main',
                culture_notes TEXT NOT NULL DEFAULT '',
                compaction_mode TEXT NOT NULL DEFAULT 'deterministic',
                token_ceiling INTEGER NOT NULL DEFAULT 200000,
                focus_seq INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                UNIQUE(scope_id, owner_key)
            );
            CREATE TABLE IF NOT EXISTS assistant_messages (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL REFERENCES assistant_sessions(id) ON DELETE CASCADE,
                seq INTEGER NOT NULL,
                role TEXT NOT NULL,
                content TEXT NOT NULL,
                status TEXT NOT NULL,
                actions_json TEXT,
                source_msg_id TEXT,
                created_at TEXT NOT NULL,
                reply_to_seq INTEGER,
                reply_snippet TEXT,
                model TEXT,
                usage_json TEXT,
                duration_ms INTEGER,
                origin TEXT,
                UNIQUE(session_id, seq)
            );
            CREATE INDEX IF NOT EXISTS assistant_messages_session_seq
                ON assistant_messages(session_id, seq);
            CREATE TABLE IF NOT EXISTS agent_scopes (
                session_id TEXT NOT NULL REFERENCES assistant_sessions(id) ON DELETE CASCADE,
                id TEXT NOT NULL,
                assistant_seq INTEGER NOT NULL,
                parent_scope_id TEXT,
                mode TEXT NOT NULL,
                status TEXT NOT NULL,
                title TEXT NOT NULL DEFAULT '',
                opened_at TEXT NOT NULL,
                sealed_at TEXT,
                seal_reason TEXT,
                PRIMARY KEY (session_id, id)
            );
            CREATE TABLE IF NOT EXISTS opencode_sessions (
                assistant_session_id TEXT PRIMARY KEY
                    REFERENCES assistant_sessions(id) ON DELETE CASCADE,
                opencode_session_id TEXT NOT NULL,
                directory TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS engine_sessions (
                engine_id TEXT NOT NULL,
                assistant_session_id TEXT NOT NULL
                    REFERENCES assistant_sessions(id) ON DELETE CASCADE,
                external_session_id TEXT NOT NULL,
                directory TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                PRIMARY KEY (engine_id, assistant_session_id)
            );
            CREATE INDEX IF NOT EXISTS agent_scopes_session
                ON agent_scopes(session_id, assistant_seq);
            CREATE TABLE IF NOT EXISTS agent_events (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL,
                scope_id TEXT NOT NULL,
                seq INTEGER NOT NULL,
                kind TEXT NOT NULL,
                call_id TEXT,
                payload_json TEXT NOT NULL,
                created_at TEXT NOT NULL,
                UNIQUE(session_id, scope_id, seq),
                FOREIGN KEY (session_id, scope_id)
                    REFERENCES agent_scopes(session_id, id) ON DELETE CASCADE
            );
            CREATE TABLE IF NOT EXISTS agent_traces (
                session_id TEXT NOT NULL,
                scope_id TEXT NOT NULL,
                seq INTEGER NOT NULL,
                stage TEXT NOT NULL,
                message TEXT NOT NULL,
                data_json TEXT,
                created_at TEXT NOT NULL,
                PRIMARY KEY (session_id, scope_id, seq),
                FOREIGN KEY (session_id, scope_id)
                    REFERENCES agent_scopes(session_id, id) ON DELETE CASCADE
            );
            CREATE TABLE IF NOT EXISTS agent_permission_rules (
                session_id TEXT NOT NULL REFERENCES assistant_sessions(id) ON DELETE CASCADE,
                tool TEXT NOT NULL,
                pattern TEXT NOT NULL,
                created_at TEXT NOT NULL,
                PRIMARY KEY (session_id, tool, pattern)
            );
            CREATE TABLE IF NOT EXISTS agent_sessions (
                id TEXT PRIMARY KEY,
                project_scope_id TEXT NOT NULL,
                session_kind TEXT NOT NULL,
                parent_session_id TEXT,
                parent_action_id TEXT,
                owner_key TEXT,
                engine_id TEXT NOT NULL,
                external_session_id TEXT,
                event_scope_id TEXT NOT NULL,
                label TEXT NOT NULL DEFAULT '',
                interaction_mode TEXT NOT NULL,
                model TEXT,
                thinking TEXT,
                status TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS agent_sessions_project
                ON agent_sessions(project_scope_id);
            CREATE UNIQUE INDEX IF NOT EXISTS agent_sessions_owner
                ON agent_sessions(project_scope_id, owner_key) WHERE owner_key IS NOT NULL;
            CREATE TABLE IF NOT EXISTS symbol_breadcrumbs (
                root TEXT NOT NULL,
                scope_id TEXT NOT NULL,
                symbol_name TEXT NOT NULL,
                def_file TEXT NOT NULL,
                def_line INTEGER NOT NULL,
                visibility TEXT NOT NULL,
                kind TEXT NOT NULL,
                caller_file TEXT,
                caller_scope_id TEXT,
                caller_root TEXT,
                caller_line INTEGER,
                caller_name TEXT,
                caller_id TEXT,
                preview TEXT,
                detail TEXT,
                untrusted_boundary INTEGER NOT NULL DEFAULT 0,
                boundary_kind TEXT
            );
            CREATE INDEX IF NOT EXISTS symbol_breadcrumbs_symbol_name
                ON symbol_breadcrumbs(symbol_name);
            CREATE INDEX IF NOT EXISTS symbol_breadcrumbs_def_file
                ON symbol_breadcrumbs(def_file);
            CREATE INDEX IF NOT EXISTS symbol_breadcrumbs_caller_file
                ON symbol_breadcrumbs(caller_file);
            CREATE TABLE IF NOT EXISTS goals (
                project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                id TEXT NOT NULL,
                title TEXT NOT NULL,
                intent TEXT NOT NULL,
                constraints_json TEXT NOT NULL DEFAULT '[]',
                revision INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                PRIMARY KEY (project_id, id)
            );
            CREATE TABLE IF NOT EXISTS goal_revisions (
                project_id INTEGER NOT NULL,
                id TEXT NOT NULL,
                goal_id TEXT NOT NULL,
                revision INTEGER NOT NULL,
                title TEXT NOT NULL,
                intent TEXT NOT NULL,
                constraints_json TEXT NOT NULL DEFAULT '[]',
                status TEXT NOT NULL,
                author TEXT NOT NULL,
                note TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                PRIMARY KEY (project_id, id),
                UNIQUE(project_id, goal_id, revision)
            );
            CREATE TABLE IF NOT EXISTS skills (
                project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                id TEXT NOT NULL,
                name TEXT NOT NULL,
                description TEXT NOT NULL DEFAULT '',
                instructions TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                PRIMARY KEY (project_id, id)
            );
            CREATE TABLE IF NOT EXISTS plans (
                project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                id TEXT NOT NULL,
                goal_id TEXT NOT NULL,
                goal_revision INTEGER NOT NULL,
                skill_id TEXT NOT NULL,
                title TEXT NOT NULL,
                summary TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                PRIMARY KEY (project_id, id)
            );
            CREATE TABLE IF NOT EXISTS plan_patches (
                project_id INTEGER NOT NULL,
                plan_id TEXT NOT NULL,
                id TEXT NOT NULL,
                position INTEGER NOT NULL,
                title TEXT NOT NULL,
                summary TEXT NOT NULL DEFAULT '',
                status TEXT NOT NULL DEFAULT 'planned',
                schema_ids_json TEXT NOT NULL DEFAULT '[]',
                draft_ids_json TEXT NOT NULL DEFAULT '[]',
                depends_on_json TEXT NOT NULL DEFAULT '[]',
                PRIMARY KEY (project_id, plan_id, id)
            );
            CREATE TABLE IF NOT EXISTS project_goal_state (
                project_id INTEGER PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
                active_goal_id TEXT,
                active_skill_id TEXT NOT NULL DEFAULT 'builtin-default',
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS type_definitions (
                project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                id TEXT NOT NULL,
                name TEXT NOT NULL,
                kind TEXT NOT NULL DEFAULT 'model',
                description TEXT NOT NULL DEFAULT '',
                fields_json TEXT NOT NULL DEFAULT '[]',
                definition TEXT NOT NULL DEFAULT '',
                source_file TEXT,
                origin TEXT NOT NULL DEFAULT 'authored',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                PRIMARY KEY (project_id, id)
            );
            CREATE TABLE IF NOT EXISTS annotations (
                project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                id TEXT NOT NULL,
                target_kind TEXT NOT NULL,
                target_id TEXT NOT NULL,
                target_name TEXT,
                title TEXT NOT NULL,
                body TEXT NOT NULL,
                status TEXT NOT NULL DEFAULT 'open',
                author TEXT NOT NULL DEFAULT 'user',
                author_kind TEXT NOT NULL DEFAULT 'user',
                anchor_json TEXT,
                change_id TEXT,
                resolved_by TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                PRIMARY KEY (project_id, id)
            );
            CREATE TABLE IF NOT EXISTS annotation_replies (
                project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                id TEXT NOT NULL,
                annotation_id TEXT NOT NULL,
                author TEXT NOT NULL,
                body TEXT NOT NULL,
                status TEXT NOT NULL DEFAULT 'note',
                change_id TEXT,
                created_at TEXT NOT NULL,
                PRIMARY KEY (project_id, id)
            );
            CREATE TABLE IF NOT EXISTS change_blueprints (
                project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                id TEXT NOT NULL,
                title TEXT NOT NULL,
                summary TEXT NOT NULL DEFAULT '',
                annotation_ids_json TEXT NOT NULL DEFAULT '[]',
                status TEXT NOT NULL DEFAULT 'preview',
                created_by TEXT NOT NULL DEFAULT 'user',
                applied_at TEXT,
                promoted_at TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                PRIMARY KEY (project_id, id)
            );
            CREATE TABLE IF NOT EXISTS change_blueprint_patches (
                project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                blueprint_id TEXT NOT NULL,
                position INTEGER NOT NULL,
                id TEXT NOT NULL,
                proposed_json TEXT NOT NULL,
                status TEXT NOT NULL DEFAULT 'preview',
                applied_at TEXT,
                PRIMARY KEY (project_id, blueprint_id, position)
            );
            CREATE TABLE IF NOT EXISTS graph_change_events (
                id TEXT PRIMARY KEY,
                project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                revision INTEGER NOT NULL,
                source TEXT NOT NULL,
                changed_paths_json TEXT NOT NULL DEFAULT '[]',
                added_count INTEGER NOT NULL DEFAULT 0,
                modified_count INTEGER NOT NULL DEFAULT 0,
                removed_count INTEGER NOT NULL DEFAULT 0,
                moved_count INTEGER NOT NULL DEFAULT 0,
                formatted_count INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS graph_change_events_project_revision
                ON graph_change_events(project_id, revision);
            CREATE TABLE IF NOT EXISTS graph_function_changes (
                id TEXT PRIMARY KEY,
                event_id TEXT NOT NULL REFERENCES graph_change_events(id) ON DELETE CASCADE,
                project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                revision INTEGER NOT NULL,
                function_id TEXT NOT NULL,
                function_name TEXT NOT NULL,
                file_path TEXT NOT NULL,
                change_kind TEXT NOT NULL,
                added_lines INTEGER NOT NULL DEFAULT 0,
                removed_lines INTEGER NOT NULL DEFAULT 0,
                diff_text TEXT,
                prev_ast_hash TEXT,
                next_ast_hash TEXT,
                changed_step_ids_json TEXT,
                reviewed_at TEXT,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS graph_function_changes_project_revision
                ON graph_function_changes(project_id, revision);
            CREATE INDEX IF NOT EXISTS graph_function_changes_event
                ON graph_function_changes(event_id);
            CREATE TABLE IF NOT EXISTS watcher_profiles (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                engine_id TEXT NOT NULL DEFAULT '',
                model TEXT,
                thinking TEXT,
                instructions TEXT NOT NULL DEFAULT '',
                allowed_tools_json TEXT NOT NULL DEFAULT '[]',
                mode TEXT NOT NULL DEFAULT 'nudge',
                countdown_seconds INTEGER NOT NULL DEFAULT 20,
                presence_aware INTEGER NOT NULL DEFAULT 1,
                max_consecutive_turns INTEGER NOT NULL DEFAULT 5,
                session_policy TEXT NOT NULL DEFAULT 'persistent',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS watcher_scope_state (
                project_scope_id TEXT NOT NULL,
                watcher_id TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 0,
                last_session_id TEXT,
                consecutive_turns INTEGER NOT NULL DEFAULT 0,
                last_finding TEXT,
                updated_at TEXT NOT NULL,
                PRIMARY KEY(project_scope_id, watcher_id)
            );
            CREATE INDEX IF NOT EXISTS watcher_scope_state_project
                ON watcher_scope_state(project_scope_id);
            CREATE TABLE IF NOT EXISTS open_findings (
                project_scope_id TEXT NOT NULL,
                watcher_id TEXT NOT NULL,
                finding_key TEXT NOT NULL,
                severity TEXT NOT NULL,
                title TEXT NOT NULL,
                detail TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                resolved_at TEXT,
                PRIMARY KEY(project_scope_id, watcher_id, finding_key)
            );
            CREATE INDEX IF NOT EXISTS open_findings_project_watcher
                ON open_findings(project_scope_id, watcher_id, resolved_at);
            CREATE TABLE IF NOT EXISTS turns (
                id TEXT PRIMARY KEY,
                project_scope_id TEXT NOT NULL,
                owner_key TEXT NOT NULL,
                origin TEXT,
                owner_kind TEXT NOT NULL,
                status TEXT NOT NULL,
                queued_at TEXT NOT NULL,
                started_at TEXT,
                finished_at TEXT,
                assistant_session_id TEXT,
                user_seq INTEGER,
                assistant_seq INTEGER,
                scope_id TEXT,
                error TEXT,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS turns_conversation
                ON turns(project_scope_id, owner_key, queued_at, id);
            CREATE INDEX IF NOT EXISTS turns_scope
                ON turns(assistant_session_id, scope_id);
            CREATE TABLE IF NOT EXISTS session_inbox (
                id TEXT PRIMARY KEY,
                assistant_session_id TEXT NOT NULL
                    REFERENCES assistant_sessions(id) ON DELETE CASCADE,
                project_scope_id TEXT NOT NULL,
                owner_key TEXT NOT NULL,
                seq INTEGER NOT NULL,
                delivery TEXT NOT NULL,
                text TEXT NOT NULL,
                request_json TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                UNIQUE(assistant_session_id, seq)
            );
            CREATE INDEX IF NOT EXISTS session_inbox_session
                ON session_inbox(assistant_session_id, seq);
            "#,
        )?;
        // Schema 20: concepts became project-local skills. Move old rows and columns in place
        // so every existing goal/concept database survives the upgrade.
        let has_old_skills_table: i64 = connection.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'concepts'",
            [],
            |row| row.get(0),
        )?;
        if has_old_skills_table > 0 {
            connection.execute_batch(
                r#"
                INSERT OR REPLACE INTO skills
                    (project_id, id, name, description, instructions, created_at, updated_at)
                SELECT project_id, id, name, description, instructions, created_at, updated_at
                FROM concepts;
                DROP TABLE concepts;
                "#,
            )?;
        }
        let plan_columns: Vec<String> = connection
            .prepare("PRAGMA table_info(plans)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if plan_columns.iter().any(|name| name == "concept_id") {
            connection.execute_batch("ALTER TABLE plans RENAME COLUMN concept_id TO skill_id")?;
        }
        let state_columns: Vec<String> = connection
            .prepare("PRAGMA table_info(project_goal_state)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if state_columns.iter().any(|name| name == "active_concept_id") {
            connection.execute_batch(
                "ALTER TABLE project_goal_state RENAME COLUMN active_concept_id TO active_skill_id",
            )?;
        }
        // Add the ID columns in place so existing project history survives the upgrade.
        for (table, column, statement) in [
            (
                "functions",
                "class_name",
                "ALTER TABLE functions ADD COLUMN class_name TEXT",
            ),
            (
                "parameters",
                "input_id",
                "ALTER TABLE parameters ADD COLUMN input_id TEXT NOT NULL DEFAULT ''",
            ),
            (
                "draft_fn_steps",
                "code",
                "ALTER TABLE draft_fn_steps ADD COLUMN code TEXT NOT NULL DEFAULT ''",
            ),
            (
                "draft_fn_steps",
                "language",
                "ALTER TABLE draft_fn_steps ADD COLUMN language TEXT NOT NULL DEFAULT ''",
            ),
            (
                "steps",
                "input_ids_json",
                "ALTER TABLE steps ADD COLUMN input_ids_json TEXT NOT NULL DEFAULT '[]'",
            ),
            (
                "schemas",
                "origin",
                "ALTER TABLE schemas ADD COLUMN origin TEXT NOT NULL DEFAULT 'authored'",
            ),
            (
                "schemas",
                "source_file",
                "ALTER TABLE schemas ADD COLUMN source_file TEXT",
            ),
            (
                "schema_relations",
                "source_field",
                "ALTER TABLE schema_relations ADD COLUMN source_field TEXT",
            ),
            (
                "fn_schema_edges",
                "target_kind",
                "ALTER TABLE fn_schema_edges ADD COLUMN target_kind TEXT NOT NULL DEFAULT 'schema'",
            ),
            (
                "fn_schema_edges",
                "target_id",
                "ALTER TABLE fn_schema_edges ADD COLUMN target_id TEXT NOT NULL DEFAULT ''",
            ),
            ("steps", "line", "ALTER TABLE steps ADD COLUMN line INTEGER"),
            (
                "steps",
                "end_line",
                "ALTER TABLE steps ADD COLUMN end_line INTEGER",
            ),
            (
                "steps",
                "code_hash",
                "ALTER TABLE steps ADD COLUMN code_hash TEXT",
            ),
            (
                "assistant_messages",
                "reply_to_seq",
                "ALTER TABLE assistant_messages ADD COLUMN reply_to_seq INTEGER",
            ),
            (
                "assistant_messages",
                "reply_snippet",
                "ALTER TABLE assistant_messages ADD COLUMN reply_snippet TEXT",
            ),
            (
                "assistant_messages",
                "model",
                "ALTER TABLE assistant_messages ADD COLUMN model TEXT",
            ),
            (
                "assistant_messages",
                "usage_json",
                "ALTER TABLE assistant_messages ADD COLUMN usage_json TEXT",
            ),
            (
                "assistant_messages",
                "duration_ms",
                "ALTER TABLE assistant_messages ADD COLUMN duration_ms INTEGER",
            ),
            (
                "assistant_messages",
                "origin",
                "ALTER TABLE assistant_messages ADD COLUMN origin TEXT",
            ),
        ] {
            let exists = connection
                .prepare(&format!("PRAGMA table_info({table})"))?
                .query_map([], |row| row.get::<_, String>(1))?
                .collect::<rusqlite::Result<Vec<_>>>()?
                .iter()
                .any(|name| name == column);
            if !exists {
                connection.execute(statement, [])?;
            }
        }
        let agent_events_have_session = connection
            .prepare("PRAGMA table_info(agent_events)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .iter()
            .any(|name| name == "session_id");
        if !agent_events_have_session {
            // Schema 18: namespace execution scopes/events/traces by assistant session
            // so `s2` in two projects can never overwrite or broadcast into each other.
            connection.pragma_update(None, "foreign_keys", "OFF")?;
            let transaction = connection.unchecked_transaction()?;
            transaction.execute_batch(
                r#"
                CREATE TABLE agent_scopes_v18 (
                    session_id TEXT NOT NULL REFERENCES assistant_sessions(id) ON DELETE CASCADE,
                    id TEXT NOT NULL,
                    assistant_seq INTEGER NOT NULL,
                    parent_scope_id TEXT,
                    mode TEXT NOT NULL,
                    status TEXT NOT NULL,
                    title TEXT NOT NULL DEFAULT '',
                    opened_at TEXT NOT NULL,
                    sealed_at TEXT,
                    seal_reason TEXT,
                    PRIMARY KEY (session_id, id)
                );
                INSERT INTO agent_scopes_v18
                    (session_id, id, assistant_seq, parent_scope_id, mode, status, title,
                     opened_at, sealed_at, seal_reason)
                SELECT session_id, id, assistant_seq, parent_scope_id, mode, status, title,
                       opened_at, sealed_at, seal_reason
                FROM agent_scopes;
                CREATE TABLE agent_events_v18 (
                    id TEXT PRIMARY KEY,
                    session_id TEXT NOT NULL,
                    scope_id TEXT NOT NULL,
                    seq INTEGER NOT NULL,
                    kind TEXT NOT NULL,
                    call_id TEXT,
                    payload_json TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    UNIQUE(session_id, scope_id, seq),
                    FOREIGN KEY (session_id, scope_id)
                        REFERENCES agent_scopes_v18(session_id, id) ON DELETE CASCADE
                );
                INSERT INTO agent_events_v18
                    (id, session_id, scope_id, seq, kind, call_id, payload_json, created_at)
                SELECT e.id, s.session_id, e.scope_id, e.seq, e.kind, e.call_id, e.payload_json, e.created_at
                FROM agent_events e
                JOIN agent_scopes s ON s.id = e.scope_id;
                CREATE TABLE agent_traces_v18 (
                    session_id TEXT NOT NULL,
                    scope_id TEXT NOT NULL,
                    seq INTEGER NOT NULL,
                    stage TEXT NOT NULL,
                    message TEXT NOT NULL,
                    data_json TEXT,
                    created_at TEXT NOT NULL,
                    PRIMARY KEY (session_id, scope_id, seq),
                    FOREIGN KEY (session_id, scope_id)
                        REFERENCES agent_scopes_v18(session_id, id) ON DELETE CASCADE
                );
                INSERT INTO agent_traces_v18
                    (session_id, scope_id, seq, stage, message, data_json, created_at)
                SELECT s.session_id, t.scope_id, t.seq, t.stage, t.message, t.data_json, t.created_at
                FROM agent_traces t
                JOIN agent_scopes s ON s.id = t.scope_id;
                DROP TABLE agent_events;
                DROP TABLE agent_traces;
                DROP TABLE agent_scopes;
                ALTER TABLE agent_scopes_v18 RENAME TO agent_scopes;
                ALTER TABLE agent_events_v18 RENAME TO agent_events;
                ALTER TABLE agent_traces_v18 RENAME TO agent_traces;
                CREATE INDEX agent_scopes_session ON agent_scopes(session_id, assistant_seq);
                CREATE INDEX agent_events_scope_seq ON agent_events(session_id, scope_id, seq);
                CREATE INDEX agent_traces_scope_seq ON agent_traces(session_id, scope_id, seq);
                "#,
            )?;
            transaction.commit()?;
            connection.pragma_update(None, "foreign_keys", "ON")?;
        }
        let assistant_sessions_have_owner = connection
            .prepare("PRAGMA table_info(assistant_sessions)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .iter()
            .any(|name| name == "owner_key");
        if !assistant_sessions_have_owner {
            // Schema 28: one session per `(scope_id, owner_key)` so a persistent
            // watcher session can coexist with the human thread. Existing rows
            // belong to the human and migrate as `main`.
            connection.pragma_update(None, "foreign_keys", "OFF")?;
            let transaction = connection.unchecked_transaction()?;
            transaction.execute_batch(
                r#"
                CREATE TABLE assistant_sessions_v28 (
                    id TEXT PRIMARY KEY,
                    scope_id TEXT NOT NULL,
                    owner_key TEXT NOT NULL DEFAULT 'main',
                    culture_notes TEXT NOT NULL DEFAULT '',
                    compaction_mode TEXT NOT NULL DEFAULT 'deterministic',
                    token_ceiling INTEGER NOT NULL DEFAULT 200000,
                    focus_seq INTEGER NOT NULL DEFAULT 0,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    UNIQUE(scope_id, owner_key)
                );
                INSERT INTO assistant_sessions_v28
                    (id, scope_id, owner_key, culture_notes, compaction_mode,
                     token_ceiling, focus_seq, created_at, updated_at)
                SELECT id, scope_id, 'main', culture_notes, compaction_mode,
                       token_ceiling, focus_seq, created_at, updated_at
                FROM assistant_sessions;
                DROP TABLE assistant_sessions;
                ALTER TABLE assistant_sessions_v28 RENAME TO assistant_sessions;
                "#,
            )?;
            transaction.commit()?;
            connection.pragma_update(None, "foreign_keys", "ON")?;
        }
        // Schema 30: explicit author kind plus optional sub-anchor columns on
        // annotations. Existing rows belong to their recorded author and carry
        // no anchor, so both columns are additive ALTERs.
        let annotation_columns: Vec<String> = connection
            .prepare("PRAGMA table_info(annotations)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let has_author_kind = annotation_columns.iter().any(|name| name == "author_kind");
        let has_anchor_json = annotation_columns.iter().any(|name| name == "anchor_json");
        if !has_author_kind {
            connection.execute_batch(
                "ALTER TABLE annotations ADD COLUMN author_kind TEXT NOT NULL DEFAULT 'user';
                 UPDATE annotations SET author_kind = CASE WHEN author = 'agent' THEN 'agent' ELSE 'user' END;",
            )?;
        }
        if !has_anchor_json {
            connection.execute_batch("ALTER TABLE annotations ADD COLUMN anchor_json TEXT;")?;
        }
        // Created after the v17 -> v18 rebuild because legacy event/trace tables lack session_id.
        connection.execute_batch(
            r#"
            CREATE INDEX IF NOT EXISTS agent_events_scope_seq
                ON agent_events(session_id, scope_id, seq);
            CREATE INDEX IF NOT EXISTS agent_traces_scope_seq
                ON agent_traces(session_id, scope_id, seq);
            "#,
        )?;
        // Backfill the discriminator/id columns for stores created before D-34.
        connection.execute(
            "UPDATE fn_schema_edges
             SET target_kind = CASE WHEN COALESCE(target_kind, '') = '' THEN 'schema' ELSE target_kind END,
                 target_id = CASE WHEN COALESCE(target_id, '') = '' THEN target_schema_id ELSE target_id END",
            [],
        )?;
        // Carry pre-kernel OpenCode session bindings into the generic engine table.
        connection.execute(
            "INSERT OR IGNORE INTO engine_sessions
                 (engine_id, assistant_session_id, external_session_id, directory, created_at, updated_at)
             SELECT 'opencode', assistant_session_id, opencode_session_id, directory, created_at, updated_at
             FROM opencode_sessions",
            [],
        )?;
        connection.execute(
            "INSERT INTO meta (key, value) VALUES ('schema_version', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [STORE_SCHEMA_VERSION.to_string()],
        )?;
        Ok(())
    }

    /// Creates the folder when missing and stores a blueprint without replacing a scanned graph.
    pub fn create_project(
        &self,
        path: &Path,
        blueprint: &ProjectBlueprint,
    ) -> Result<ProjectSummary> {
        // Normalize and validate first so no blank or unsafe value can reach storage.
        let blueprint = blueprint.normalized();
        blueprint.validate().map_err(anyhow::Error::msg)?;

        if !path.exists() {
            fs::create_dir_all(path)
                .with_context(|| format!("creating project directory {}", path.display()))?;
        }
        let canonical = fs::canonicalize(path)
            .with_context(|| format!("resolving project root {}", path.display()))?;
        if !canonical.is_dir() {
            bail!("project path {} is not a directory", canonical.display());
        }
        let root = root_text(&canonical);
        let display_root = canonical
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| ".".to_owned());
        let now = Utc::now().to_rfc3339();

        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let existing: Option<i64> = transaction
            .query_row("SELECT id FROM projects WHERE root = ?1", [&root], |row| {
                row.get(0)
            })
            .optional()?;

        // An existing scan keeps its graph; only the blueprint metadata is refreshed.
        let summary = match existing {
            Some(project_id) => {
                transaction.execute(
                    "UPDATE projects SET label = ?1, note = ?2, updated_at = ?3 WHERE id = ?4",
                    params![
                        blueprint.name,
                        blueprint.notes.as_deref().unwrap_or(""),
                        now,
                        project_id,
                    ],
                )?;
                let (stored_display, generated_at, function_count, file_count, revision) =
                    transaction.query_row(
                        "SELECT display_root, generated_at, function_count, file_count, revision
                         FROM projects WHERE id = ?1",
                        [project_id],
                        |row| {
                            Ok((
                                row.get::<_, String>(0)?,
                                row.get::<_, String>(1)?,
                                row.get::<_, i64>(2)?,
                                row.get::<_, i64>(3)?,
                                row.get::<_, i64>(4)?,
                            ))
                        },
                    )?;
                ProjectSummary {
                    root: root.clone(),
                    display_root: stored_display,
                    label: blueprint.name.clone(),
                    note: blueprint.notes.clone().unwrap_or_default(),
                    generated_at,
                    function_count: function_count.max(0) as usize,
                    file_count: file_count.max(0) as usize,
                    revision,
                    updated_at: now.clone(),
                }
            }
            None => {
                let graph = FnGraph {
                    tool: "fnscope".to_owned(),
                    schema_version: "1.0.0".to_owned(),
                    generated_at: now.clone(),
                    root_dir: root.clone(),
                    functions: Vec::new(),
                };
                let summary = self.upsert_graph_in(
                    &transaction,
                    Path::new(&root),
                    &display_root,
                    &blueprint.name,
                    blueprint.notes.as_deref().unwrap_or(""),
                    &graph,
                    "manual",
                )?;
                ProjectSummary {
                    root: root.clone(),
                    display_root: display_root.clone(),
                    label: blueprint.name.clone(),
                    note: blueprint.notes.clone().unwrap_or_default(),
                    generated_at: now.clone(),
                    function_count: summary.function_count,
                    file_count: summary.file_count,
                    revision: summary.revision,
                    updated_at: now.clone(),
                }
            }
        };

        let project_id: i64 =
            transaction.query_row("SELECT id FROM projects WHERE root = ?1", [&root], |row| {
                row.get(0)
            })?;
        transaction.execute(
            "INSERT INTO blueprints
             (project_id, name, language, framework, database, notes, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(project_id) DO UPDATE SET
                name = excluded.name,
                language = excluded.language,
                framework = excluded.framework,
                database = excluded.database,
                notes = excluded.notes,
                updated_at = excluded.updated_at",
            params![
                project_id,
                blueprint.name,
                blueprint.language,
                blueprint.framework,
                blueprint.database,
                blueprint.notes,
                now,
            ],
        )?;
        transaction.commit()?;
        write_skill_file(Path::new(&root), &default_skill())?;

        Ok(summary)
    }

    /// Reads the blueprint for a canonical project root.
    pub fn blueprint(&self, path: &Path) -> Result<Option<ProjectBlueprint>> {
        let key = canonical_root(path)?;
        let connection = self.lock();
        let blueprint = connection
            .query_row(
                "SELECT name, language, framework, database, notes
                 FROM blueprints
                 WHERE project_id = (SELECT id FROM projects WHERE root = ?1)",
                [&key],
                |row| {
                    Ok(ProjectBlueprint {
                        name: row.get(0)?,
                        language: row.get(1)?,
                        framework: row.get(2)?,
                        database: row.get(3)?,
                        notes: row.get(4)?,
                    })
                },
            )
            .optional()?;
        Ok(blueprint)
    }

    /// Loads the blueprint, schemas and drafts for one project in one call.
    ///
    /// The three lists are read under separate connections; the snapshot is a
    /// point-in-time view for a read-only check and never writes.
    pub fn blueprint_snapshot(&self, root: &Path) -> Result<BlueprintSnapshot> {
        Ok(BlueprintSnapshot {
            blueprint: self.blueprint(root)?,
            schemas: self.list_schemas(root)?,
            drafts: self.list_drafts(root)?,
        })
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.connection
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Canonical project key: absolute, symlink-free, forward slashes.
pub fn canonical_root(path: &Path) -> Result<String> {
    let canonical = fs::canonicalize(path)
        .with_context(|| format!("resolving project root {}", path.display()))?;
    Ok(root_text(&canonical))
}

/// Converts a canonical path to the text stored in SQLite.
fn root_text(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    if let Some(rest) = text.strip_prefix("//?/UNC/") {
        format!("//{rest}")
    } else if let Some(rest) = text.strip_prefix("//?/") {
        rest.to_owned()
    } else {
        text
    }
}

/// Per-user database path for the current platform.
pub fn default_path() -> PathBuf {
    if let Some(path) = env::var_os("FNSCOPE_DB") {
        if !path.is_empty() {
            return PathBuf::from(path);
        }
    }
    if cfg!(target_os = "windows") {
        let base = env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| {
                env::var_os("USERPROFILE")
                    .map(|home| PathBuf::from(home).join("AppData").join("Local"))
            })
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("fnscope").join(DB_FILE)
    } else if cfg!(target_os = "macos") {
        let home = env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        home.join("Library")
            .join("Application Support")
            .join("fnscope")
            .join(DB_FILE)
    } else {
        let base = env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|path| !path.as_os_str().is_empty())
            .or_else(|| {
                env::var_os("HOME").map(|home| PathBuf::from(home).join(".local").join("share"))
            })
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("fnscope").join(DB_FILE)
    }
}

/// A live workspace server record, written beside the store so clients can find the port and process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveServer {
    /// Loopback port the workspace server is bound to.
    pub port: u16,
    /// Host process id owning the server, used to detect a stale record.
    pub pid: u32,
    /// Canonical database path the server owns, so a client can reject a split store.
    pub db: Option<PathBuf>,
}

/// Path of the active-server file: `server.json` for the default store, a per-database
/// name for an explicit `--db`, so two stores in one directory never overwrite each other.
pub fn active_server_path(db_path: Option<&Path>) -> PathBuf {
    let db = db_path.map(Path::to_path_buf).unwrap_or_else(default_path);
    let parent = db.parent().unwrap_or_else(|| Path::new("."));
    let is_default = db_path.is_none() || same_path(&db, &default_path());
    if is_default {
        parent.join("server.json")
    } else {
        let name = db
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("fnscope.db");
        parent.join(format!("{name}.server.json"))
    }
}

/// Compares two paths without requiring either file to exist.
fn same_path(left: &Path, right: &Path) -> bool {
    fn absolute(path: &Path) -> PathBuf {
        fs::canonicalize(path).unwrap_or_else(|_| {
            if path.is_absolute() {
                path.to_path_buf()
            } else {
                env::current_dir()
                    .map(|cwd| cwd.join(path))
                    .unwrap_or_else(|_| path.to_path_buf())
            }
        })
    }
    absolute(left) == absolute(right)
}

/// Writes the active-server record atomically, creating the parent directory when missing.
pub fn write_active_server(path: &Path, server: &ActiveServer) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).with_context(|| {
                format!("creating active-server directory {}", parent.display())
            })?;
        }
    }
    let mut value = serde_json::json!({ "port": server.port, "pid": server.pid });
    if let Some(db) = &server.db {
        value["db"] = serde_json::Value::String(db.to_string_lossy().into_owned());
    }
    let temp = path.with_file_name(format!(
        ".{}.tmp",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("server.json")
    ));
    fs::write(&temp, value.to_string())
        .with_context(|| format!("writing active-server record {}", temp.display()))?;
    let _ = fs::remove_file(path);
    fs::rename(&temp, path)
        .with_context(|| format!("installing active-server record {}", path.display()))
}

/// Reads the active-server record: `Ok(None)` for a missing file, an error for a malformed one.
pub fn read_active_server(path: &Path) -> Result<Option<ActiveServer>> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => {
            return Err(err)
                .with_context(|| format!("reading active-server record {}", path.display()));
        }
    };
    let value: serde_json::Value = serde_json::from_str(&text)
        .with_context(|| format!("parsing active-server record {}", path.display()))?;
    let port = value
        .get("port")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| anyhow::anyhow!("active-server record is missing a valid \"port\""))?;
    let pid = value
        .get("pid")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| anyhow::anyhow!("active-server record is missing a valid \"pid\""))?;
    let port = u16::try_from(port)
        .map_err(|_| anyhow::anyhow!("active-server port {port} is out of range"))?;
    let pid = u32::try_from(pid)
        .map_err(|_| anyhow::anyhow!("active-server pid {pid} is out of range"))?;
    let db = value.get("db").and_then(|v| v.as_str()).map(PathBuf::from);
    Ok(Some(ActiveServer { port, pid, db }))
}

/// Removes the active-server record, ignoring a missing file.
pub fn remove_active_server(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => {
            Err(err).with_context(|| format!("removing active-server record {}", path.display()))
        }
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
