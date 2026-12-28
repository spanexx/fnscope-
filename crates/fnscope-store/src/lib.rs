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

/// Prompt-share cap for one recall payload, matching the builder's recall slot.
const RECALL_TOKEN_CAP: usize = 15_000;

/// Monotonic suffix so ids stay unique even within one nanosecond.
static ASSISTANT_ID_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Builds a locally unique `as_<hex>` / `am_<hex>` id.
fn new_assistant_id(prefix: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let counter = ASSISTANT_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}_{nanos:032x}{counter:04x}")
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

    /// Replaces one project graph atomically and returns the stored project summary.
    pub fn upsert_graph(
        &self,
        root: &Path,
        display_root: &str,
        label: &str,
        note: &str,
        graph: &FnGraph,
    ) -> Result<ProjectSummary> {
        let summary = self.upsert_graph_from(root, display_root, label, note, graph, "manual")?;
        let key = canonical_root(root)?;
        let connection = self.lock();
        let (display_root, generated_at, updated_at) = connection.query_row(
            "SELECT display_root, generated_at, updated_at FROM projects WHERE root = ?1",
            [&key],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )?;
        Ok(ProjectSummary {
            root: key,
            display_root,
            label: label.to_owned(),
            note: note.to_owned(),
            generated_at,
            function_count: summary.function_count,
            file_count: summary.file_count,
            revision: summary.revision,
            updated_at,
        })
    }

    /// Replaces one project graph and records the function-level change ledger.
    ///
    /// `source` names the trigger (`manual`, `watcher`, `agent`, …) so the UI can
    /// explain why a revision appeared.
    pub fn upsert_graph_from(
        &self,
        root: &Path,
        display_root: &str,
        label: &str,
        note: &str,
        graph: &FnGraph,
        source: &str,
    ) -> Result<GraphChangeSummary> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let summary =
            self.upsert_graph_in(&transaction, root, display_root, label, note, graph, source)?;
        transaction.commit()?;
        Ok(summary)
    }

    /// Writes one graph inside a caller-owned transaction and records its change ledger.
    fn upsert_graph_in(
        &self,
        transaction: &rusqlite::Transaction<'_>,
        root: &Path,
        display_root: &str,
        label: &str,
        note: &str,
        graph: &FnGraph,
        source: &str,
    ) -> Result<GraphChangeSummary> {
        graph.validate().map_err(anyhow::Error::msg)?;
        let root = canonical_root(root)?;
        let display_root = if display_root.trim().is_empty() {
            ".".to_owned()
        } else {
            display_root.to_owned()
        };
        let file_count = graph
            .functions
            .iter()
            .map(|function| function.file_path.as_str())
            .collect::<BTreeSet<_>>()
            .len();
        let now = Utc::now().to_rfc3339();

        // Read the previous rows before they are replaced so the ledger can explain the delta.
        let existing: Option<(i64, i64, i64)> = transaction
            .query_row(
                "SELECT id, revision, file_count FROM projects WHERE root = ?1",
                [&root],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let old_functions = match existing {
            Some((project_id, _, _)) => load_stored_functions(transaction, project_id)?,
            None => Vec::new(),
        };
        let (changes, shifted) = classify_graph_changes(
            transaction,
            existing.map(|row| row.0),
            &old_functions,
            &graph.functions,
        )?;
        let stored_file_count = existing.map(|row| row.2.max(0) as usize).unwrap_or(0);
        // A rescan that finds the same functions, files, sources and lines must not
        // rewrite the graph or bump the revision, or every watcher tick would
        // invalidate UI caches.
        if changes.is_empty()
            && !shifted
            && existing.is_some()
            && old_functions.len() == graph.functions.len()
            && stored_file_count == file_count
        {
            let (project_id, revision, _) = existing.expect("checked above");
            return Ok(GraphChangeSummary {
                project_id: project_id.to_string(),
                revision,
                function_count: graph.functions.len(),
                file_count,
                added: 0,
                modified: 0,
                removed: 0,
                moved: 0,
                formatted: 0,
                unchanged: true,
                event_id: None,
                added_ids: Vec::new(),
                modified_ids: Vec::new(),
                removed_ids: Vec::new(),
                moved_ids: Vec::new(),
                formatted_ids: Vec::new(),
                changed_paths: Vec::new(),
            });
        }

        transaction.execute(
            "INSERT INTO projects
             (root, display_root, label, note, tool, schema_version, generated_at,
              function_count, file_count, revision, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1, ?10)
             ON CONFLICT(root) DO UPDATE SET
                display_root = excluded.display_root,
                label = CASE WHEN excluded.label = '' THEN projects.label ELSE excluded.label END,
                note = CASE WHEN excluded.note = '' THEN projects.note ELSE excluded.note END,
                tool = excluded.tool,
                schema_version = excluded.schema_version,
                generated_at = excluded.generated_at,
                function_count = excluded.function_count,
                file_count = excluded.file_count,
                revision = projects.revision + 1,
                updated_at = excluded.updated_at",
            params![
                root,
                display_root,
                label,
                note,
                graph.tool,
                graph.schema_version,
                graph.generated_at,
                graph.functions.len() as i64,
                file_count as i64,
                now,
            ],
        )?;
        let (project_id, revision): (i64, i64) = transaction.query_row(
            "SELECT id, revision FROM projects WHERE root = ?1",
            [&root],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;

        let mut added_ids = Vec::new();
        let mut modified_ids = Vec::new();
        let mut removed_ids = Vec::new();
        let mut moved_ids = Vec::new();
        let mut formatted_ids = Vec::new();
        for change in &changes {
            match change.change_kind.as_str() {
                "added" => added_ids.push(change.function_id.clone()),
                "modified" => modified_ids.push(change.function_id.clone()),
                "removed" => removed_ids.push(change.function_id.clone()),
                "moved" => moved_ids.push(change.function_id.clone()),
                "formatted" => formatted_ids.push(change.function_id.clone()),
                _ => {}
            }
        }
        let changed_paths: Vec<String> = changes
            .iter()
            .map(|change| change.file_path.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let event_id = if changes.is_empty() {
            None
        } else {
            let event_id = new_graph_change_id("gce");
            transaction.execute(
                "INSERT INTO graph_change_events
                 (id, project_id, revision, source, changed_paths_json, added_count,
                  modified_count, removed_count, moved_count, formatted_count, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    event_id,
                    project_id,
                    revision,
                    source,
                    serde_json::to_string(&changed_paths)?,
                    added_ids.len() as i64,
                    modified_ids.len() as i64,
                    removed_ids.len() as i64,
                    moved_ids.len() as i64,
                    formatted_ids.len() as i64,
                    now,
                ],
            )?;
            for change in &changes {
                transaction.execute(
                    "INSERT INTO graph_function_changes
                     (id, event_id, project_id, revision, function_id, function_name, file_path,
                      change_kind, added_lines, removed_lines, diff_text, prev_ast_hash,
                      next_ast_hash, changed_step_ids_json, reviewed_at, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14,
                             NULL, ?15)",
                    params![
                        new_graph_change_id("gfc"),
                        event_id,
                        project_id,
                        revision,
                        change.function_id,
                        change.function_name,
                        change.file_path,
                        change.change_kind,
                        change.added_lines,
                        change.removed_lines,
                        change.diff_text,
                        change.prev_ast_hash,
                        change.next_ast_hash,
                        change.changed_step_ids_json,
                        now,
                    ],
                )?;
            }
            // Keep the ledger small: the UI only hydrates recent unreviewed changes.
            transaction.execute(
                "DELETE FROM graph_change_events
                 WHERE project_id = ?1
                   AND id NOT IN (
                       SELECT id FROM graph_change_events
                       WHERE project_id = ?1
                       ORDER BY revision DESC, created_at DESC, id DESC
                       LIMIT 100
                   )",
                [project_id],
            )?;
            Some(event_id)
        };

        for table in [
            "parameters",
            "steps",
            "callers",
            "errors",
            "return_fields",
            "functions",
        ] {
            transaction.execute(
                &format!("DELETE FROM {table} WHERE project_id = ?1"),
                [project_id],
            )?;
        }

        for (position, function) in graph.functions.iter().enumerate() {
            transaction.execute(
                "INSERT INTO functions
                 (project_id, id, position, name, module, class_name, file_path, line, ast_hash,
                  version, runtime, purity, timeout_ms, description, source_code, returns_type,
                  permissions_json, tags_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
                params![
                    project_id,
                    function.id,
                    position as i64,
                    function.name,
                    function.module,
                    function.class_name,
                    function.file_path,
                    function.line as i64,
                    function.ast_hash,
                    function.version,
                    function.runtime,
                    purity_text(function.purity),
                    function.timeout_ms as i64,
                    function.description,
                    function.source_code,
                    function.returns.type_,
                    serde_json::to_string(&function.permissions)?,
                    serde_json::to_string(&function.tags)?,
                ],
            )?;

            for (index, parameter) in function.parameters.iter().enumerate() {
                transaction.execute(
                    "INSERT INTO parameters
                     (project_id, function_id, position, name, input_id, type, required, default_json, description)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        project_id,
                        function.id,
                        index as i64,
                        parameter.name,
                        parameter.input_id,
                        parameter.type_,
                        parameter.required as i64,
                        parameter
                            .default_value
                            .as_ref()
                            .map(serde_json::to_string)
                            .transpose()?,
                        parameter.description,
                    ],
                )?;
            }

            for (index, step) in function.steps.iter().enumerate() {
                transaction.execute(
                    "INSERT INTO steps
                     (project_id, function_id, position, id, kind, calls_fn_id, title, code,
                      inputs_json, input_ids_json, output, detail, line, end_line, code_hash)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
                    params![
                        project_id,
                        function.id,
                        index as i64,
                        step.id,
                        step_kind_text(step.kind),
                        step.calls_fn_id,
                        step.title,
                        step.code,
                        serde_json::to_string(&step.inputs)?,
                        serde_json::to_string(&step.input_ids)?,
                        step.output,
                        step.detail,
                        step.line.map(i64::from),
                        step.end_line.map(i64::from),
                        step.code_hash,
                    ],
                )?;
            }

            for (index, caller) in function.called_by.iter().enumerate() {
                transaction.execute(
                    "INSERT INTO callers
                     (project_id, function_id, position, fn_id, name, module, call_site)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        project_id,
                        function.id,
                        index as i64,
                        caller.fn_id,
                        caller.name,
                        caller.module,
                        caller.call_site,
                    ],
                )?;
            }

            for (index, error) in function.errors.iter().enumerate() {
                transaction.execute(
                    "INSERT INTO errors
                     (project_id, function_id, position, code, status, \"when\")
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        project_id,
                        function.id,
                        index as i64,
                        error.code,
                        error.status.map(i64::from),
                        error.when,
                    ],
                )?;
            }

            for (index, field) in function.returns.fields.iter().enumerate() {
                transaction.execute(
                    "INSERT INTO return_fields
                     (project_id, function_id, position, name, type)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        project_id,
                        function.id,
                        index as i64,
                        field.name,
                        field.type_,
                    ],
                )?;
            }
        }

        Ok(GraphChangeSummary {
            project_id: project_id.to_string(),
            revision,
            function_count: graph.functions.len(),
            file_count,
            added: added_ids.len(),
            modified: modified_ids.len(),
            removed: removed_ids.len(),
            moved: moved_ids.len(),
            formatted: formatted_ids.len(),
            unchanged: false,
            event_id,
            added_ids,
            modified_ids,
            removed_ids,
            moved_ids,
            formatted_ids,
            changed_paths,
        })
    }

    /// Lists the newest change events for a project and their function rows.
    ///
    /// Events are newest first; changes inside each event are oldest first so a UI
    /// can replay them in the order they happened. `unreviewed_only` filters the
    /// function rows by `reviewed_at IS NULL`; `limit` is clamped to 1..=200.
    pub fn list_project_changes(
        &self,
        root: &Path,
        unreviewed_only: bool,
        limit: usize,
    ) -> Result<(Vec<GraphChangeEvent>, Vec<GraphFunctionChange>)> {
        let key = canonical_root(root)?;
        let limit = limit.clamp(1, 200) as i64;
        let connection = self.lock();
        let Some(project_id) = project_id_for(&connection, &key)? else {
            return Ok((Vec::new(), Vec::new()));
        };
        let mut statement = connection.prepare(
            "SELECT id, project_id, revision, source, changed_paths_json, added_count,
                    modified_count, removed_count, moved_count, formatted_count, created_at
             FROM graph_change_events
             WHERE project_id = ?1
             ORDER BY revision DESC, created_at DESC, id DESC
             LIMIT ?2",
        )?;
        let rows = statement.query_map(params![project_id, limit], |row| {
            Ok(GraphChangeEvent {
                id: row.get(0)?,
                project_id: row.get::<_, i64>(1)?.to_string(),
                revision: row.get(2)?,
                source: row.get(3)?,
                changed_paths_json: row.get(4)?,
                added_count: row.get(5)?,
                modified_count: row.get(6)?,
                removed_count: row.get(7)?,
                moved_count: row.get(8)?,
                formatted_count: row.get(9)?,
                created_at: row.get(10)?,
            })
        })?;
        let mut events = Vec::new();
        for row in rows {
            events.push(row?);
        }
        drop(statement);

        let mut changes = Vec::new();
        for event in &events {
            let mut statement = connection.prepare(
                "SELECT id, event_id, project_id, revision, function_id, function_name,
                        file_path, change_kind, added_lines, removed_lines, diff_text,
                        prev_ast_hash, next_ast_hash, changed_step_ids_json, reviewed_at,
                        created_at
                 FROM graph_function_changes
                 WHERE event_id = ?1 AND (?2 = 0 OR reviewed_at IS NULL)
                 ORDER BY created_at ASC, id ASC",
            )?;
            let rows = statement.query_map(params![event.id, unreviewed_only as i64], |row| {
                Ok(GraphFunctionChange {
                    id: row.get(0)?,
                    event_id: row.get(1)?,
                    project_id: row.get::<_, i64>(2)?.to_string(),
                    revision: row.get(3)?,
                    function_id: row.get(4)?,
                    function_name: row.get(5)?,
                    file_path: row.get(6)?,
                    change_kind: row.get(7)?,
                    added_lines: row.get(8)?,
                    removed_lines: row.get(9)?,
                    diff_text: row.get(10)?,
                    prev_ast_hash: row.get(11)?,
                    next_ast_hash: row.get(12)?,
                    changed_step_ids_json: row.get(13)?,
                    reviewed_at: row.get(14)?,
                    created_at: row.get(15)?,
                })
            })?;
            for row in rows {
                changes.push(row?);
            }
        }
        Ok((events, changes))
    }

    /// Stamps `reviewed_at` on pending changes and returns how many rows it touched.
    ///
    /// `None` reviews every unreviewed change in the project; `Some(ids)` only the
    /// rows whose function id is listed, so a UI can dismiss one badge at a time.
    pub fn mark_project_changes_reviewed(
        &self,
        root: &Path,
        function_ids: Option<&[String]>,
    ) -> Result<usize> {
        let key = canonical_root(root)?;
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let Some(project_id) = project_id_for(&transaction, &key)? else {
            return Ok(0);
        };
        let now = Utc::now().to_rfc3339();
        let reviewed = match function_ids {
            Some(ids) => {
                let mut reviewed = 0;
                {
                    let mut statement = transaction.prepare(
                        "UPDATE graph_function_changes
                         SET reviewed_at = ?1
                         WHERE project_id = ?2 AND function_id = ?3 AND reviewed_at IS NULL",
                    )?;
                    for id in ids {
                        reviewed += statement.execute(params![now, project_id, id])?;
                    }
                }
                reviewed
            }
            None => transaction.execute(
                "UPDATE graph_function_changes
                 SET reviewed_at = ?1
                 WHERE project_id = ?2 AND reviewed_at IS NULL",
                params![now, project_id],
            )?,
        };
        transaction.commit()?;
        Ok(reviewed)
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

    /// Inserts a schema with generated ids; a duplicate id is reported, not overwritten.
    pub fn create_schema(&self, root: &Path, schema: &SchemaRecord) -> Result<CreateSchemaOutcome> {
        let mut schema = schema.normalized();
        schema.ensure_ids();
        schema.validate().map_err(anyhow::Error::msg)?;
        let key = canonical_root(root)?;
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let Some(project_id) = project_id_for(&transaction, &key)? else {
            bail!("project is not registered: {key}");
        };
        let duplicate: bool = transaction.query_row(
            "SELECT COUNT(*) FROM schemas WHERE project_id = ?1 AND id = ?2",
            params![project_id, schema.id],
            |row| row.get::<_, i64>(0),
        )? > 0;
        if duplicate {
            return Ok(CreateSchemaOutcome::Duplicate);
        }
        let known = known_schema_ids(&transaction, project_id)?;
        validate_relation_targets(&schema, &known)?;
        let position: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(position), -1) + 1 FROM schemas WHERE project_id = ?1",
            [project_id],
            |row| row.get(0),
        )?;
        transaction.execute(
            "INSERT INTO schemas
             (project_id, id, position, name, description, origin, source_file, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                project_id,
                schema.id,
                position,
                schema.name,
                schema.description,
                schema.origin,
                schema.source_file,
                Utc::now().to_rfc3339(),
            ],
        )?;
        insert_schema_children(&transaction, project_id, &schema)?;
        transaction.commit()?;
        Ok(CreateSchemaOutcome::Created(schema))
    }

    /// Inserts or fully replaces one schema while keeping its creation position.
    pub fn upsert_schema(&self, root: &Path, schema: &SchemaRecord) -> Result<SchemaRecord> {
        let mut schema = schema.normalized();
        schema.ensure_ids();
        schema.validate().map_err(anyhow::Error::msg)?;
        let key = canonical_root(root)?;
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let Some(project_id) = project_id_for(&transaction, &key)? else {
            bail!("project is not registered: {key}");
        };
        let known = known_schema_ids(&transaction, project_id)?;
        validate_relation_targets(&schema, &known)?;
        let existing_position: Option<i64> = transaction
            .query_row(
                "SELECT position FROM schemas WHERE project_id = ?1 AND id = ?2",
                params![project_id, schema.id],
                |row| row.get(0),
            )
            .optional()?;
        let position = match existing_position {
            Some(position) => position,
            None => transaction.query_row(
                "SELECT COALESCE(MAX(position), -1) + 1 FROM schemas WHERE project_id = ?1",
                [project_id],
                |row| row.get(0),
            )?,
        };
        transaction.execute(
            "INSERT INTO schemas
             (project_id, id, position, name, description, origin, source_file, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(project_id, id) DO UPDATE SET
                name = excluded.name,
                description = excluded.description,
                origin = excluded.origin,
                source_file = excluded.source_file,
                updated_at = excluded.updated_at",
            params![
                project_id,
                schema.id,
                position,
                schema.name,
                schema.description,
                schema.origin,
                schema.source_file,
                Utc::now().to_rfc3339(),
            ],
        )?;
        transaction.execute(
            "DELETE FROM schema_fields WHERE project_id = ?1 AND schema_id = ?2",
            params![project_id, schema.id],
        )?;
        transaction.execute(
            "DELETE FROM schema_relations WHERE project_id = ?1 AND schema_id = ?2",
            params![project_id, schema.id],
        )?;
        insert_schema_children(&transaction, project_id, &schema)?;
        transaction.commit()?;
        Ok(schema)
    }

    /// Lists every schema for a project in creation order with its children.
    pub fn list_schemas(&self, root: &Path) -> Result<Vec<SchemaRecord>> {
        let key = canonical_root(root)?;
        let connection = self.lock();
        let Some(project_id) = project_id_for(&connection, &key)? else {
            bail!("project is not registered: {key}");
        };
        load_project_schemas(&connection, project_id)
    }

    /// Reads one schema, or `None` when the project has no such id.
    pub fn get_schema(&self, root: &Path, schema_id: &str) -> Result<Option<SchemaRecord>> {
        Ok(self
            .list_schemas(root)?
            .into_iter()
            .find(|schema| schema.id == schema_id))
    }

    /// Merges scanned candidates beside authored schemas; authored rows are never modified.
    pub fn upsert_scanned_schemas(
        &self,
        root: &Path,
        schemas: &[SchemaRecord],
        links: &[FunctionSchemaLink],
    ) -> Result<ScannedMerge> {
        let key = canonical_root(root)?;
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let Some(project_id) = project_id_for(&transaction, &key)? else {
            bail!("project is not registered: {key}");
        };
        let existing = load_project_schemas(&transaction, project_id)?;
        let mut by_source_name: BTreeMap<(String, String), usize> = BTreeMap::new();
        let mut by_name: BTreeMap<String, usize> = BTreeMap::new();
        for (index, schema) in existing.iter().enumerate() {
            if let Some(source_file) = &schema.source_file {
                by_source_name.insert(
                    (
                        source_file.to_ascii_lowercase(),
                        schema.name.to_ascii_lowercase(),
                    ),
                    index,
                );
            }
            by_name
                .entry(schema.name.to_ascii_lowercase())
                .or_insert(index);
        }

        let mut merge = ScannedMerge::default();
        let mut id_remap: BTreeMap<String, String> = BTreeMap::new();
        let now = Utc::now().to_rfc3339();
        for candidate in schemas {
            let mut candidate = candidate.clone();
            if candidate.origin.trim().is_empty() {
                candidate.origin = "scanned".to_owned();
            }
            let mut candidate = candidate.normalized();
            candidate.ensure_ids();
            candidate.validate().map_err(anyhow::Error::msg)?;
            let candidate_id = candidate.id.clone();

            let source_key = candidate.source_file.as_ref().map(|source_file| {
                (
                    source_file.to_ascii_lowercase(),
                    candidate.name.to_ascii_lowercase(),
                )
            });
            let matched = source_key
                .as_ref()
                .and_then(|key| by_source_name.get(key).copied())
                .or_else(|| by_name.get(&candidate.name.to_ascii_lowercase()).copied());

            match matched {
                Some(index) => {
                    let existing_schema = &existing[index];
                    id_remap.insert(candidate_id, existing_schema.id.clone());
                    if existing_schema.origin.eq_ignore_ascii_case("authored") {
                        merge.protected += 1;
                        continue;
                    }
                    let merged = merge_scanned_schema(existing_schema, &candidate);
                    transaction.execute(
                        "UPDATE schemas
                         SET name = ?1, description = ?2, origin = ?3, source_file = ?4,
                             updated_at = ?5
                         WHERE project_id = ?6 AND id = ?7",
                        params![
                            merged.name,
                            merged.description,
                            merged.origin,
                            merged.source_file,
                            now,
                            project_id,
                            merged.id,
                        ],
                    )?;
                    transaction.execute(
                        "DELETE FROM schema_fields WHERE project_id = ?1 AND schema_id = ?2",
                        params![project_id, merged.id],
                    )?;
                    transaction.execute(
                        "DELETE FROM schema_relations WHERE project_id = ?1 AND schema_id = ?2",
                        params![project_id, merged.id],
                    )?;
                    insert_schema_children(&transaction, project_id, &merged)?;
                    merge.updated += 1;
                }
                None => {
                    id_remap.insert(candidate_id.clone(), candidate_id.clone());
                    let position: i64 = transaction.query_row(
                        "SELECT COALESCE(MAX(position), -1) + 1 FROM schemas WHERE project_id = ?1",
                        [project_id],
                        |row| row.get(0),
                    )?;
                    transaction.execute(
                        "INSERT INTO schemas
                         (project_id, id, position, name, description, origin, source_file,
                          updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                        params![
                            project_id,
                            candidate.id,
                            position,
                            candidate.name,
                            candidate.description,
                            candidate.origin,
                            candidate.source_file,
                            now,
                        ],
                    )?;
                    insert_schema_children(&transaction, project_id, &candidate)?;
                    merge.created += 1;
                }
            }
        }

        transaction.execute(
            "DELETE FROM function_schema_links WHERE project_id = ?1",
            [project_id],
        )?;
        let known = known_schema_ids(&transaction, project_id)?;
        for link in links {
            let schema_id = id_remap
                .get(&link.schema_id)
                .cloned()
                .unwrap_or_else(|| link.schema_id.clone());
            if !known.contains(&schema_id) {
                continue;
            }
            merge.links += transaction.execute(
                "INSERT OR IGNORE INTO function_schema_links (project_id, fn_id, schema_id, kind)
                 VALUES (?1, ?2, ?3, ?4)",
                params![project_id, link.fn_id, schema_id, link.kind],
            )?;
        }
        transaction.commit()?;
        Ok(merge)
    }

    /// Touchpoints inferred by the last scan, for One Hop / Split / Node badges.
    pub fn schema_links(&self, root: &Path) -> Result<Vec<FunctionSchemaLink>> {
        let key = canonical_root(root)?;
        let connection = self.lock();
        let Some(project_id) = project_id_for(&connection, &key)? else {
            bail!("project is not registered: {key}");
        };
        let mut statement = connection.prepare(
            "SELECT fn_id, schema_id, kind FROM function_schema_links
             WHERE project_id = ?1 ORDER BY fn_id, schema_id, kind",
        )?;
        let rows = statement.query_map([project_id], |row| {
            Ok(FunctionSchemaLink {
                fn_id: row.get(0)?,
                schema_id: row.get(1)?,
                kind: row.get(2)?,
            })
        })?;
        let mut links = Vec::new();
        for row in rows {
            links.push(row?);
        }
        Ok(links)
    }

    /// Deletes a schema unless another schema still points at it.
    pub fn delete_schema(&self, root: &Path, schema_id: &str) -> Result<DeleteSchemaOutcome> {
        let key = canonical_root(root)?;
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let Some(project_id) = project_id_for(&transaction, &key)? else {
            return Ok(DeleteSchemaOutcome::NotFound);
        };
        let existing: Option<(String, Option<String>, String, Option<String>)> = transaction
            .query_row(
                "SELECT name, description, origin, source_file FROM schemas
                 WHERE project_id = ?1 AND id = ?2",
                params![project_id, schema_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        let Some((name, description, origin, source_file)) = existing else {
            return Ok(DeleteSchemaOutcome::NotFound);
        };
        let fields = load_schema_fields(&transaction, project_id, schema_id)?;
        let relations = load_schema_relations(&transaction, project_id, schema_id)?;

        let mut referrers: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
        {
            let mut statement = transaction.prepare(
                "SELECT s.id, s.name, r.id
                 FROM schema_relations r
                 JOIN schemas s ON s.project_id = r.project_id AND s.id = r.schema_id
                 WHERE r.project_id = ?1 AND r.target_schema_id = ?2 AND r.schema_id <> ?2
                 ORDER BY s.position, s.id, r.position",
            )?;
            let rows = statement.query_map(params![project_id, schema_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?;
            for row in rows {
                let (referrer_id, referrer_name, relation_id) = row?;
                referrers
                    .entry(referrer_id)
                    .or_insert_with(|| (referrer_name, Vec::new()))
                    .1
                    .push(relation_id);
            }
        }
        let mut draft_referrers: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
        {
            let mut statement = transaction.prepare(
                "SELECT d.id, d.name, e.id
                 FROM fn_schema_edges e
                 JOIN draft_functions d ON d.project_id = e.project_id AND d.id = e.fn_id
                 WHERE e.project_id = ?1 AND e.target_kind = 'schema' AND e.target_id = ?2
                 ORDER BY d.position, d.id, e.position",
            )?;
            let rows = statement.query_map(params![project_id, schema_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?;
            for row in rows {
                let (referrer_id, referrer_name, edge_id) = row?;
                draft_referrers
                    .entry(referrer_id)
                    .or_insert_with(|| (referrer_name, Vec::new()))
                    .1
                    .push(edge_id);
            }
        }
        if !referrers.is_empty() || !draft_referrers.is_empty() {
            return Ok(DeleteSchemaOutcome::Referenced {
                schemas: referrers
                    .into_iter()
                    .map(|(schema_id, (name, relation_ids))| SchemaReferrer {
                        schema_id,
                        name,
                        relation_ids,
                    })
                    .collect(),
                drafts: draft_referrers
                    .into_iter()
                    .map(|(fn_id, (name, edge_ids))| DraftSchemaReferrer {
                        fn_id,
                        name,
                        edge_ids,
                    })
                    .collect(),
            });
        }

        transaction.execute(
            "DELETE FROM schema_relations WHERE project_id = ?1 AND schema_id = ?2",
            params![project_id, schema_id],
        )?;
        transaction.execute(
            "DELETE FROM schema_fields WHERE project_id = ?1 AND schema_id = ?2",
            params![project_id, schema_id],
        )?;
        transaction.execute(
            "DELETE FROM schemas WHERE project_id = ?1 AND id = ?2",
            params![project_id, schema_id],
        )?;
        transaction.execute(
            "DELETE FROM function_schema_links WHERE project_id = ?1 AND schema_id = ?2",
            params![project_id, schema_id],
        )?;
        transaction.commit()?;
        Ok(DeleteSchemaOutcome::Deleted(SchemaRecord {
            id: schema_id.to_owned(),
            name,
            description,
            fields,
            relations,
            origin,
            source_file,
        }))
    }

    /// Inserts a draft with generated ids; a duplicate id is reported, not overwritten.
    pub fn create_draft(&self, root: &Path, draft: &DraftFnRecord) -> Result<CreateDraftOutcome> {
        let mut draft = draft.normalized();
        draft.ensure_ids();
        draft.validate().map_err(anyhow::Error::msg)?;
        let key = canonical_root(root)?;
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let Some(project_id) = project_id_for(&transaction, &key)? else {
            bail!("project is not registered: {key}");
        };
        let duplicate: bool = transaction.query_row(
            "SELECT COUNT(*) FROM draft_functions WHERE project_id = ?1 AND id = ?2",
            params![project_id, draft.id],
            |row| row.get::<_, i64>(0),
        )? > 0;
        if duplicate {
            return Ok(CreateDraftOutcome::Duplicate);
        }
        let known_schemas = known_schema_ids(&transaction, project_id)?;
        let known_drafts = known_draft_ids(&transaction, project_id, None)?;
        validate_draft_edge_targets(&draft, &known_schemas, &known_drafts)?;
        let position: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(position), -1) + 1 FROM draft_functions WHERE project_id = ?1",
            [project_id],
            |row| row.get(0),
        )?;
        let errors = serde_json::to_string(&draft.errors).context("encoding draft errors")?;
        transaction.execute(
            "INSERT INTO draft_functions
             (project_id, id, position, kind, name, module, description, returns, errors_json,
              updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                project_id,
                draft.id,
                position,
                draft.kind,
                draft.name,
                draft.module,
                draft.description,
                draft.returns,
                errors,
                Utc::now().to_rfc3339(),
            ],
        )?;
        insert_draft_children(&transaction, project_id, &draft)?;
        transaction.commit()?;
        Ok(CreateDraftOutcome::Created(draft))
    }

    /// Inserts or fully replaces one draft while keeping its creation position.
    pub fn upsert_draft(&self, root: &Path, draft: &DraftFnRecord) -> Result<DraftFnRecord> {
        let mut draft = draft.normalized();
        draft.ensure_ids();
        draft.validate().map_err(anyhow::Error::msg)?;
        let key = canonical_root(root)?;
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let Some(project_id) = project_id_for(&transaction, &key)? else {
            bail!("project is not registered: {key}");
        };
        let known_schemas = known_schema_ids(&transaction, project_id)?;
        let known_drafts = known_draft_ids(&transaction, project_id, Some(&draft.id))?;
        validate_draft_edge_targets(&draft, &known_schemas, &known_drafts)?;
        let existing_position: Option<i64> = transaction
            .query_row(
                "SELECT position FROM draft_functions WHERE project_id = ?1 AND id = ?2",
                params![project_id, draft.id],
                |row| row.get(0),
            )
            .optional()?;
        let position = match existing_position {
            Some(position) => position,
            None => transaction.query_row(
                "SELECT COALESCE(MAX(position), -1) + 1 FROM draft_functions WHERE project_id = ?1",
                [project_id],
                |row| row.get(0),
            )?,
        };
        let errors = serde_json::to_string(&draft.errors).context("encoding draft errors")?;
        transaction.execute(
            "INSERT INTO draft_functions
             (project_id, id, position, kind, name, module, description, returns, errors_json,
              updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(project_id, id) DO UPDATE SET
                kind = excluded.kind,
                name = excluded.name,
                module = excluded.module,
                description = excluded.description,
                returns = excluded.returns,
                errors_json = excluded.errors_json,
                updated_at = excluded.updated_at",
            params![
                project_id,
                draft.id,
                position,
                draft.kind,
                draft.name,
                draft.module,
                draft.description,
                draft.returns,
                errors,
                Utc::now().to_rfc3339(),
            ],
        )?;
        transaction.execute(
            "DELETE FROM draft_fn_inputs WHERE project_id = ?1 AND fn_id = ?2",
            params![project_id, draft.id],
        )?;
        transaction.execute(
            "DELETE FROM draft_fn_steps WHERE project_id = ?1 AND fn_id = ?2",
            params![project_id, draft.id],
        )?;
        transaction.execute(
            "DELETE FROM fn_schema_edges WHERE project_id = ?1 AND fn_id = ?2",
            params![project_id, draft.id],
        )?;
        insert_draft_children(&transaction, project_id, &draft)?;
        transaction.commit()?;
        Ok(draft)
    }

    /// Lists every draft for a project in creation order with its children.
    pub fn list_drafts(&self, root: &Path) -> Result<Vec<DraftFnRecord>> {
        let key = canonical_root(root)?;
        let connection = self.lock();
        let Some(project_id) = project_id_for(&connection, &key)? else {
            bail!("project is not registered: {key}");
        };
        let mut drafts = Vec::new();
        {
            let mut statement = connection.prepare(
                "SELECT id, kind, name, module, description, returns, errors_json
                 FROM draft_functions WHERE project_id = ?1 ORDER BY position, id",
            )?;
            let rows = statement.query_map([project_id], |row| {
                let errors_json: String = row.get(6)?;
                Ok(DraftFnRecord {
                    id: row.get(0)?,
                    kind: row.get(1)?,
                    name: row.get(2)?,
                    module: row.get(3)?,
                    description: row.get(4)?,
                    inputs: Vec::new(),
                    steps: Vec::new(),
                    returns: row.get(5)?,
                    errors: serde_json::from_str(&errors_json).unwrap_or_default(),
                    edges: Vec::new(),
                })
            })?;
            for row in rows {
                drafts.push(row?);
            }
        }
        let mut inputs_by: BTreeMap<String, Vec<DraftFnInput>> = BTreeMap::new();
        {
            let mut statement = connection.prepare(
                "SELECT fn_id, id, name, field_type, required, default_value
                 FROM draft_fn_inputs WHERE project_id = ?1 ORDER BY position",
            )?;
            let rows = statement.query_map([project_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    DraftFnInput {
                        id: row.get(1)?,
                        name: row.get(2)?,
                        field_type: row.get(3)?,
                        required: row.get::<_, i64>(4)? != 0,
                        default: row.get(5)?,
                    },
                ))
            })?;
            for row in rows {
                let (fn_id, input) = row?;
                inputs_by.entry(fn_id).or_default().push(input);
            }
        }
        let mut steps_by: BTreeMap<String, Vec<DraftFnStep>> = BTreeMap::new();
        {
            let mut statement = connection.prepare(
                "SELECT fn_id, id, title, detail, code, language
                 FROM draft_fn_steps WHERE project_id = ?1 ORDER BY position",
            )?;
            let rows = statement.query_map([project_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    DraftFnStep {
                        id: row.get(1)?,
                        title: row.get(2)?,
                        detail: row.get(3)?,
                        code: row.get(4)?,
                        language: row.get(5)?,
                    },
                ))
            })?;
            for row in rows {
                let (fn_id, step) = row?;
                steps_by.entry(fn_id).or_default().push(step);
            }
        }
        let mut edges_by: BTreeMap<String, Vec<FnSchemaEdge>> = BTreeMap::new();
        {
            let mut statement = connection.prepare(
                "SELECT fn_id, id, target_kind, target_id, kind, label
                 FROM fn_schema_edges WHERE project_id = ?1 ORDER BY position",
            )?;
            let rows = statement.query_map([project_id], |row| {
                let fn_id: String = row.get(0)?;
                Ok((
                    fn_id.clone(),
                    FnSchemaEdge {
                        id: row.get(1)?,
                        fn_id,
                        target_kind: row.get(2)?,
                        target_id: row.get(3)?,
                        kind: row.get(4)?,
                        label: row.get(5)?,
                    },
                ))
            })?;
            for row in rows {
                let (fn_id, edge) = row?;
                edges_by.entry(fn_id).or_default().push(edge);
            }
        }
        for draft in &mut drafts {
            draft.inputs = inputs_by.remove(&draft.id).unwrap_or_default();
            draft.steps = steps_by.remove(&draft.id).unwrap_or_default();
            draft.edges = edges_by.remove(&draft.id).unwrap_or_default();
        }
        Ok(drafts)
    }

    /// Reads one draft, or `None` when the project has no such id.
    pub fn get_draft(&self, root: &Path, fn_id: &str) -> Result<Option<DraftFnRecord>> {
        Ok(self
            .list_drafts(root)?
            .into_iter()
            .find(|draft| draft.id == fn_id))
    }

    /// Removes one draft and all of its child rows.
    pub fn delete_draft(&self, root: &Path, fn_id: &str) -> Result<DeleteDraftOutcome> {
        let key = canonical_root(root)?;
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let Some(project_id) = project_id_for(&transaction, &key)? else {
            return Ok(DeleteDraftOutcome::NotFound);
        };
        let existing: Option<DraftFnRecord> = transaction
            .query_row(
                "SELECT id, kind, name, module, description, returns, errors_json
                 FROM draft_functions WHERE project_id = ?1 AND id = ?2",
                params![project_id, fn_id],
                |row| {
                    let errors_json: String = row.get(6)?;
                    Ok(DraftFnRecord {
                        id: row.get(0)?,
                        kind: row.get(1)?,
                        name: row.get(2)?,
                        module: row.get(3)?,
                        description: row.get(4)?,
                        inputs: Vec::new(),
                        steps: Vec::new(),
                        returns: row.get(5)?,
                        errors: serde_json::from_str(&errors_json).unwrap_or_default(),
                        edges: Vec::new(),
                    })
                },
            )
            .optional()?;
        let Some(mut draft) = existing else {
            return Ok(DeleteDraftOutcome::NotFound);
        };
        draft.inputs = load_draft_inputs(&transaction, project_id, fn_id)?;
        draft.steps = load_draft_steps(&transaction, project_id, fn_id)?;
        draft.edges = load_draft_edges(&transaction, project_id, fn_id)?;
        transaction.execute(
            "DELETE FROM draft_fn_inputs WHERE project_id = ?1 AND fn_id = ?2",
            params![project_id, fn_id],
        )?;
        transaction.execute(
            "DELETE FROM draft_fn_steps WHERE project_id = ?1 AND fn_id = ?2",
            params![project_id, fn_id],
        )?;
        transaction.execute(
            "DELETE FROM fn_schema_edges WHERE project_id = ?1 AND fn_id = ?2",
            params![project_id, fn_id],
        )?;
        transaction.execute(
            "DELETE FROM draft_functions WHERE project_id = ?1 AND id = ?2",
            params![project_id, fn_id],
        )?;
        transaction.commit()?;
        Ok(DeleteDraftOutcome::Deleted(draft))
    }

    /// Loads one graph by canonical root, or `None` when it was never scanned.
    pub fn load_graph(&self, root: &Path) -> Result<Option<FnGraph>> {
        let key = canonical_root(root)?;
        self.load_graph_by_key(&key)
    }

    /// Loads one graph by the canonical key already stored in the database.
    pub fn load_graph_by_key(&self, key: &str) -> Result<Option<FnGraph>> {
        let connection = self.lock();
        let project = connection
            .query_row(
                "SELECT display_root, tool, schema_version, generated_at
                 FROM projects WHERE root = ?1",
                [key],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                },
            )
            .optional()?;
        let Some((display_root, tool, schema_version, generated_at)) = project else {
            return Ok(None);
        };

        let mut statement = connection.prepare(
            "SELECT id, name, module, class_name, file_path, line, ast_hash, version, runtime,
                    purity, timeout_ms, description, source_code, returns_type, permissions_json,
                    tags_json
             FROM functions WHERE project_id = (SELECT id FROM projects WHERE root = ?1)
             ORDER BY position",
        )?;
        let rows = statement.query_map([key], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, String>(9)?,
                row.get::<_, i64>(10)?,
                row.get::<_, String>(11)?,
                row.get::<_, String>(12)?,
                row.get::<_, String>(13)?,
                row.get::<_, String>(14)?,
                row.get::<_, String>(15)?,
            ))
        })?;

        let mut functions = Vec::new();
        for row in rows {
            let (
                id,
                name,
                module,
                class_name,
                file_path,
                line,
                ast_hash,
                version,
                runtime,
                purity,
                timeout_ms,
                description,
                source_code,
                returns_type,
                permissions_json,
                tags_json,
            ) = row?;
            let parameters = self.load_parameters(&connection, key, &id)?;
            let steps = self.load_steps(&connection, key, &id)?;
            let called_by = self.load_callers(&connection, key, &id)?;
            let errors = self.load_errors(&connection, key, &id)?;
            let fields = self.load_return_fields(&connection, key, &id)?;
            functions.push(FnRecord {
                id,
                name,
                module,
                class_name,
                file_path,
                line: line.max(0) as usize,
                ast_hash,
                version,
                runtime,
                purity: parse_purity(&purity)?,
                timeout_ms: timeout_ms.max(0) as u64,
                permissions: serde_json::from_str(&permissions_json).unwrap_or_default(),
                description,
                tags: serde_json::from_str(&tags_json).unwrap_or_default(),
                called_by,
                parameters,
                steps,
                returns: ReturnShape {
                    type_: returns_type,
                    fields,
                },
                errors,
                source_code,
            });
        }

        let graph = FnGraph {
            tool,
            schema_version,
            generated_at,
            root_dir: display_root,
            functions,
        };
        graph.validate().map_err(anyhow::Error::msg)?;
        Ok(Some(graph))
    }

    fn load_parameters(
        &self,
        connection: &Connection,
        key: &str,
        function_id: &str,
    ) -> Result<Vec<Parameter>> {
        let mut statement = connection.prepare(
            "SELECT name, input_id, type, required, default_json, description FROM parameters
             WHERE project_id = (SELECT id FROM projects WHERE root = ?1)
               AND function_id = ?2 ORDER BY position",
        )?;
        let rows = statement.query_map(params![key, function_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, String>(5)?,
            ))
        })?;
        let mut parameters = Vec::new();
        for row in rows {
            let (name, input_id, type_, required, default_json, description) = row?;
            parameters.push(Parameter {
                name,
                input_id,
                type_,
                required: required != 0,
                default_value: default_json
                    .as_deref()
                    .map(serde_json::from_str)
                    .transpose()?,
                description,
            });
        }
        Ok(parameters)
    }

    fn load_steps(
        &self,
        connection: &Connection,
        key: &str,
        function_id: &str,
    ) -> Result<Vec<Step>> {
        let mut statement = connection.prepare(
            "SELECT id, kind, calls_fn_id, title, code, inputs_json, input_ids_json, output, detail,
                    line, end_line, code_hash
             FROM steps
             WHERE project_id = (SELECT id FROM projects WHERE root = ?1)
               AND function_id = ?2 ORDER BY position",
        )?;
        let rows = statement.query_map(params![key, function_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, Option<i64>>(9)?,
                row.get::<_, Option<i64>>(10)?,
                row.get::<_, Option<String>>(11)?,
            ))
        })?;
        let mut steps = Vec::new();
        for row in rows {
            let (
                id,
                kind,
                calls_fn_id,
                title,
                code,
                inputs_json,
                input_ids_json,
                output,
                detail,
                line,
                end_line,
                code_hash,
            ) = row?;
            steps.push(Step {
                id,
                kind: parse_step_kind(&kind)?,
                calls_fn_id,
                title,
                code,
                inputs: serde_json::from_str(&inputs_json).unwrap_or_default(),
                input_ids: serde_json::from_str(&input_ids_json).unwrap_or_default(),
                output,
                detail,
                line: line.and_then(|value| u32::try_from(value).ok()),
                end_line: end_line.and_then(|value| u32::try_from(value).ok()),
                code_hash,
            });
        }
        Ok(steps)
    }

    fn load_callers(
        &self,
        connection: &Connection,
        key: &str,
        function_id: &str,
    ) -> Result<Vec<CallerRef>> {
        let mut statement = connection.prepare(
            "SELECT fn_id, name, module, call_site FROM callers
             WHERE project_id = (SELECT id FROM projects WHERE root = ?1)
               AND function_id = ?2 ORDER BY position",
        )?;
        let rows = statement.query_map(params![key, function_id], |row| {
            Ok(CallerRef {
                fn_id: row.get(0)?,
                name: row.get(1)?,
                module: row.get(2)?,
                call_site: row.get(3)?,
            })
        })?;
        let mut callers = Vec::new();
        for row in rows {
            callers.push(row?);
        }
        Ok(callers)
    }

    fn load_errors(
        &self,
        connection: &Connection,
        key: &str,
        function_id: &str,
    ) -> Result<Vec<ErrorSpec>> {
        let mut statement = connection.prepare(
            "SELECT code, status, \"when\" FROM errors
             WHERE project_id = (SELECT id FROM projects WHERE root = ?1)
               AND function_id = ?2 ORDER BY position",
        )?;
        let rows = statement.query_map(params![key, function_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<i64>>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let mut errors = Vec::new();
        for row in rows {
            let (code, status, when) = row?;
            errors.push(ErrorSpec {
                code,
                status: status.and_then(|value| u16::try_from(value).ok()),
                when,
            });
        }
        Ok(errors)
    }

    fn load_return_fields(
        &self,
        connection: &Connection,
        key: &str,
        function_id: &str,
    ) -> Result<Vec<ReturnField>> {
        let mut statement = connection.prepare(
            "SELECT name, type FROM return_fields
             WHERE project_id = (SELECT id FROM projects WHERE root = ?1)
               AND function_id = ?2 ORDER BY position",
        )?;
        let rows = statement.query_map(params![key, function_id], |row| {
            Ok(ReturnField {
                name: row.get(0)?,
                type_: row.get(1)?,
            })
        })?;
        let mut fields = Vec::new();
        for row in rows {
            fields.push(row?);
        }
        Ok(fields)
    }

    /// Current revision for a canonical root, used for server cache invalidation.
    pub fn revision(&self, key: &str) -> Result<Option<i64>> {
        let connection = self.lock();
        Ok(connection
            .query_row(
                "SELECT revision FROM projects WHERE root = ?1",
                [key],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Projects ordered by most recent scan.
    pub fn list_projects(&self) -> Result<Vec<ProjectSummary>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT root, display_root, label, note, generated_at, function_count, file_count,
                    revision, updated_at FROM projects ORDER BY updated_at DESC, root",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(ProjectSummary {
                root: row.get(0)?,
                display_root: row.get(1)?,
                label: row.get(2)?,
                note: row.get(3)?,
                generated_at: row.get(4)?,
                function_count: row.get::<_, i64>(5)?.max(0) as usize,
                file_count: row.get::<_, i64>(6)?.max(0) as usize,
                revision: row.get(7)?,
                updated_at: row.get(8)?,
            })
        })?;
        let mut projects = Vec::new();
        for row in rows {
            projects.push(row?);
        }
        Ok(projects)
    }

    /// Returns the scope's human assistant session, creating it with contract defaults.
    pub fn get_or_create_assistant_session(&self, scope_id: &str) -> Result<AssistantSession> {
        self.get_or_create_assistant_session_with_defaults(scope_id, 200_000, "deterministic")
    }

    /// Creates a session for the human thread with supplied defaults, never rewriting existing rows.
    pub fn get_or_create_assistant_session_with_defaults(
        &self,
        scope_id: &str,
        token_ceiling: i64,
        compaction_mode: &str,
    ) -> Result<AssistantSession> {
        self.get_or_create_assistant_session_for_owner_with_defaults(
            scope_id,
            MAIN_SESSION_OWNER,
            token_ceiling,
            compaction_mode,
        )
    }

    /// Returns the session for one `(scope, owner)`, creating it with contract defaults.
    pub fn get_or_create_assistant_session_for_owner(
        &self,
        scope_id: &str,
        owner_key: &str,
    ) -> Result<AssistantSession> {
        self.get_or_create_assistant_session_for_owner_with_defaults(
            scope_id,
            owner_key,
            200_000,
            "deterministic",
        )
    }

    /// Creates a session for one `(scope, owner)`, never rewriting an existing row.
    pub fn get_or_create_assistant_session_for_owner_with_defaults(
        &self,
        scope_id: &str,
        owner_key: &str,
        token_ceiling: i64,
        compaction_mode: &str,
    ) -> Result<AssistantSession> {
        if !matches!(token_ceiling, 16_000 | 50_000 | 200_000) {
            bail!("token ceiling must be 16000, 50000 or 200000");
        }
        if !matches!(compaction_mode, "deterministic" | "llm") {
            bail!("compaction mode must be deterministic or llm");
        }
        let owner_key = normalize_session_owner(owner_key)?;
        let mut connection = self.lock();
        if let Some(session) = read_assistant_session(&connection, scope_id, &owner_key)? {
            return Ok(session);
        }
        let transaction = connection.transaction()?;
        let now = Utc::now().to_rfc3339();
        transaction.execute(
            "INSERT INTO assistant_sessions
                 (id, scope_id, owner_key, culture_notes, compaction_mode, token_ceiling,
                  focus_seq, created_at, updated_at)
             VALUES (?1, ?2, ?3, '', ?4, ?5, 0, ?6, ?6)
             ON CONFLICT(scope_id, owner_key) DO NOTHING",
            params![
                new_assistant_id("as"),
                scope_id,
                owner_key,
                compaction_mode,
                token_ceiling,
                now
            ],
        )?;
        let session = read_assistant_session(&transaction, scope_id, &owner_key)?
            .context("assistant session disappeared during create")?;
        transaction.commit()?;
        Ok(session)
    }

    /// Appends one turn and allocates the next monotonic seq inside the transaction.
    pub fn append_assistant_message(
        &self,
        session_id: &str,
        role: &str,
        content: &str,
        status: &str,
        actions_json: Option<&str>,
        source_msg_id: Option<&str>,
    ) -> Result<AssistantMessage> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let seq: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM assistant_messages WHERE session_id = ?1",
            [session_id],
            |row| row.get(0),
        )?;
        let id = new_assistant_id("am");
        let now = Utc::now().to_rfc3339();
        transaction.execute(
            "INSERT INTO assistant_messages
                 (id, session_id, seq, role, content, status, actions_json, source_msg_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                &id,
                session_id,
                seq,
                role,
                content,
                status,
                actions_json,
                source_msg_id,
                &now
            ],
        )?;
        let touched = transaction.execute(
            "UPDATE assistant_sessions SET updated_at = ?2 WHERE id = ?1",
            params![session_id, &now],
        )?;
        if touched == 0 {
            bail!("unknown assistant session: {session_id}");
        }
        transaction.commit()?;
        Ok(AssistantMessage {
            id,
            session_id: session_id.to_owned(),
            seq,
            role: role.to_owned(),
            content: content.to_owned(),
            status: status.to_owned(),
            actions_json: actions_json.map(str::to_owned),
            source_msg_id: source_msg_id.map(str::to_owned),
            created_at: now,
            reply_to_seq: None,
            reply_snippet: None,
            model: None,
            usage_json: None,
            duration_ms: None,
            origin: None,
        })
    }

    /// Stamps one archived message with the author when it was not the human.
    pub fn set_assistant_origin(
        &self,
        session_id: &str,
        seq: i64,
        origin: Option<&str>,
    ) -> Result<()> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let changed = transaction.execute(
            "UPDATE assistant_messages
             SET origin = ?3
             WHERE session_id = ?1 AND seq = ?2",
            params![session_id, seq, origin],
        )?;
        if changed == 0 {
            bail!(
                "unknown assistant message: {} in {session_id}",
                message_ref(seq)
            );
        }
        transaction.commit()?;
        Ok(())
    }

    /// Records which `#mN` a user turn replies to, with a frozen excerpt.
    pub fn set_assistant_reply(
        &self,
        session_id: &str,
        seq: i64,
        reply_to_seq: Option<i64>,
        snippet: Option<&str>,
    ) -> Result<()> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let changed = transaction.execute(
            "UPDATE assistant_messages
             SET reply_to_seq = ?3, reply_snippet = ?4
             WHERE session_id = ?1 AND seq = ?2",
            params![session_id, seq, reply_to_seq, snippet],
        )?;
        if changed == 0 {
            bail!(
                "unknown assistant message: {} in {session_id}",
                message_ref(seq)
            );
        }
        transaction.commit()?;
        Ok(())
    }

    /// Marks assistant placeholders left `streaming` by a dead process as interrupted.
    pub fn interrupt_streaming_assistant_messages(&self) -> Result<usize> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let changed = transaction.execute(
            "UPDATE assistant_messages SET status = 'interrupted' WHERE status = 'streaming'",
            [],
        )?;
        transaction.commit()?;
        Ok(changed)
    }

    /// Updates one placeholder's content, actions and status; absent fields are kept.
    pub fn update_assistant_message(
        &self,
        session_id: &str,
        seq: i64,
        status: &str,
        content: Option<&str>,
        actions_json: Option<&str>,
    ) -> Result<()> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let changed = transaction.execute(
            "UPDATE assistant_messages
             SET status = ?3,
                 content = COALESCE(?4, content),
                 actions_json = COALESCE(?5, actions_json)
             WHERE session_id = ?1 AND seq = ?2",
            params![session_id, seq, status, content, actions_json],
        )?;
        if changed == 0 {
            bail!(
                "unknown assistant message: {} in {session_id}",
                message_ref(seq)
            );
        }
        let now = Utc::now().to_rfc3339();
        transaction.execute(
            "UPDATE assistant_sessions SET updated_at = ?2 WHERE id = ?1",
            params![session_id, &now],
        )?;
        transaction.commit()?;
        Ok(())
    }

    /// Records the model, usage and wall time of one assistant turn.
    pub fn set_assistant_message_meta(
        &self,
        session_id: &str,
        seq: i64,
        model: Option<&str>,
        usage_json: Option<&str>,
        duration_ms: Option<i64>,
    ) -> Result<()> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let changed = transaction.execute(
            "UPDATE assistant_messages
             SET model = ?3, usage_json = ?4, duration_ms = ?5
             WHERE session_id = ?1 AND seq = ?2",
            params![session_id, seq, model, usage_json, duration_ms],
        )?;
        if changed == 0 {
            bail!(
                "unknown assistant message: {} in {session_id}",
                message_ref(seq)
            );
        }
        transaction.commit()?;
        Ok(())
    }

    /// Lists a session oldest-first, so callers can build a chronological window.
    pub fn list_assistant_messages(
        &self,
        session_id: &str,
        limit: usize,
    ) -> Result<Vec<AssistantMessage>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, session_id, seq, role, content, status, actions_json, source_msg_id,
                    reply_to_seq, reply_snippet, model, usage_json, duration_ms,
                    created_at, origin
             FROM assistant_messages
             WHERE session_id = ?1
             ORDER BY seq ASC
             LIMIT ?2",
        )?;
        let rows = statement.query_map(params![session_id, limit as i64], map_assistant_message)?;
        let mut messages = Vec::new();
        for row in rows {
            messages.push(row?);
        }
        Ok(messages)
    }

    /// Resolves one `session.recall` lookup against the archive.
    ///
    /// Ids win over a range, and a range wins over a text query. Every shape returns
    /// rows oldest-first; a text query keeps the earliest `limit` matches (default 10)
    /// so repeated identical asks see the same slice. The payload is capped at ~15K
    /// tokens, invalid refs are skipped, and wrong input never fails the turn.
    pub fn recall_assistant_messages(
        &self,
        session_id: &str,
        query: &RecallQuery,
    ) -> Result<Vec<AssistantMessage>> {
        let connection = self.lock();
        let mut selected = if !query.ids.is_empty() {
            let radius = query.radius.min(10) as i64;
            let mut by_seq = BTreeMap::new();
            for reference in &query.ids {
                let Some(seq) = parse_message_ref(reference) else {
                    continue;
                };
                let from = seq.saturating_sub(radius);
                let to = seq.saturating_add(radius);
                for message in select_assistant_range(&connection, session_id, from, to)? {
                    by_seq.entry(message.seq).or_insert(message);
                }
            }
            by_seq.into_values().collect()
        } else if query.from.is_some() || query.to.is_some() {
            let from = query
                .from
                .as_deref()
                .and_then(parse_message_ref)
                .unwrap_or(1);
            let to = query
                .to
                .as_deref()
                .and_then(parse_message_ref)
                .unwrap_or(from);
            if to < from {
                Vec::new()
            } else {
                select_assistant_range(&connection, session_id, from, to)?
            }
        } else if let Some(text) = query
            .query
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
        {
            let limit = query.limit.unwrap_or(10).clamp(1, 50) as i64;
            let pattern = format!("%{}%", escape_like(&text.to_lowercase()));
            let mut statement = connection.prepare(
                "SELECT id, session_id, seq, role, content, status, actions_json, source_msg_id,
                        reply_to_seq, reply_snippet, model, usage_json, duration_ms,
                        created_at, origin
                 FROM assistant_messages
                 WHERE session_id = ?1 AND LOWER(content) LIKE ?2 ESCAPE '\\'
                 ORDER BY seq ASC
                 LIMIT ?3",
            )?;
            let rows =
                statement.query_map(params![session_id, pattern, limit], map_assistant_message)?;
            let mut messages = Vec::new();
            for row in rows {
                messages.push(row?);
            }
            messages
        } else {
            Vec::new()
        };

        selected.sort_by_key(|message| message.seq);
        let mut selected = cap_recall(selected);
        if !query.include_actions {
            for message in &mut selected {
                message.actions_json = None;
            }
        }
        Ok(selected)
    }

    /// Advances the working-focus boundary and clears culture, keeping every message.
    pub fn reset_assistant_focus(&self, session_id: &str) -> Result<AssistantSession> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let now = Utc::now().to_rfc3339();
        let changed = transaction.execute(
            "UPDATE assistant_sessions
             SET focus_seq = COALESCE(
                     (SELECT MAX(seq) FROM assistant_messages WHERE session_id = ?1), 0),
                 culture_notes = '',
                 updated_at = ?2
             WHERE id = ?1",
            params![session_id, &now],
        )?;
        if changed == 0 {
            bail!("unknown assistant session: {session_id}");
        }
        let session = transaction
            .query_row(
                "SELECT id, scope_id, owner_key, culture_notes, compaction_mode, token_ceiling,
                        focus_seq, created_at, updated_at
                 FROM assistant_sessions WHERE id = ?1",
                [session_id],
                map_assistant_session,
            )
            .optional()?
            .context("assistant session disappeared during reset")?;
        transaction.commit()?;
        Ok(session)
    }

    /// Replaces the deterministic culture index; Clear Working Focus clears it separately.
    pub fn set_assistant_culture(&self, session_id: &str, culture_notes: &str) -> Result<()> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let now = Utc::now().to_rfc3339();
        let changed = transaction.execute(
            "UPDATE assistant_sessions
             SET culture_notes = ?2,
                 updated_at = ?3
             WHERE id = ?1",
            params![session_id, culture_notes, &now],
        )?;
        if changed == 0 {
            bail!("unknown assistant session: {session_id}");
        }
        transaction.commit()?;
        Ok(())
    }

    /// Updates the prompt budget and compaction mode, rejecting values outside the contract.
    pub fn set_assistant_settings(
        &self,
        session_id: &str,
        token_ceiling: i64,
        compaction_mode: &str,
    ) -> Result<()> {
        if !matches!(token_ceiling, 16_000 | 50_000 | 200_000) {
            bail!("token ceiling must be 16000, 50000 or 200000");
        }
        if !matches!(compaction_mode, "deterministic" | "llm") {
            bail!("compaction mode must be deterministic or llm");
        }
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let now = Utc::now().to_rfc3339();
        let changed = transaction.execute(
            "UPDATE assistant_sessions
             SET token_ceiling = ?2,
                 compaction_mode = ?3,
                 updated_at = ?4
             WHERE id = ?1",
            params![session_id, token_ceiling, compaction_mode, &now],
        )?;
        if changed == 0 {
            bail!("unknown assistant session: {session_id}");
        }
        transaction.commit()?;
        Ok(())
    }

    /// Reads the human session by its canonical scope key without creating it.
    pub fn get_assistant_session(&self, scope_id: &str) -> Result<Option<AssistantSession>> {
        self.get_assistant_session_for_owner(scope_id, MAIN_SESSION_OWNER)
    }

    /// Reads one `(scope, owner)` session without creating it.
    pub fn get_assistant_session_for_owner(
        &self,
        scope_id: &str,
        owner_key: &str,
    ) -> Result<Option<AssistantSession>> {
        let owner_key = normalize_session_owner(owner_key)?;
        let connection = self.lock();
        read_assistant_session(&connection, scope_id, &owner_key)
    }

    /// Deletes one `(scope, owner)` session and cascades its messages and bindings.
    pub fn delete_assistant_session_for_owner(
        &self,
        scope_id: &str,
        owner_key: &str,
    ) -> Result<bool> {
        let owner_key = normalize_session_owner(owner_key)?;
        let connection = self.lock();
        let deleted = connection.execute(
            "DELETE FROM assistant_sessions WHERE scope_id = ?1 AND owner_key = ?2",
            params![scope_id, owner_key],
        )?;
        Ok(deleted > 0)
    }

    /// Returns the external session bound to one conversation for one engine.
    pub fn engine_session_id(
        &self,
        engine_id: &str,
        assistant_session_id: &str,
    ) -> Result<Option<String>> {
        Ok(self
            .read_engine_session(engine_id, assistant_session_id)?
            .map(|row| row.external_session_id))
    }

    /// Reads one full engine session binding.
    pub fn read_engine_session(
        &self,
        engine_id: &str,
        assistant_session_id: &str,
    ) -> Result<Option<EngineSessionBinding>> {
        let connection = self.lock();
        Ok(connection
            .query_row(
                "SELECT engine_id, assistant_session_id, external_session_id, directory,
                        created_at, updated_at
                 FROM engine_sessions
                 WHERE engine_id = ?1 AND assistant_session_id = ?2",
                params![engine_id, assistant_session_id],
                map_engine_session,
            )
            .optional()?)
    }

    /// Lists every engine binding for one fnscope conversation.
    pub fn list_engine_sessions(
        &self,
        assistant_session_id: &str,
    ) -> Result<Vec<EngineSessionBinding>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT engine_id, assistant_session_id, external_session_id, directory,
                    created_at, updated_at
             FROM engine_sessions
             WHERE assistant_session_id = ?1
             ORDER BY engine_id ASC",
        )?;
        let rows = statement.query_map([assistant_session_id], map_engine_session)?;
        let mut bindings = Vec::new();
        for row in rows {
            bindings.push(row?);
        }
        Ok(bindings)
    }

    /// Binds one fnscope conversation to one engine's external session (upsert).
    pub fn set_engine_session(
        &self,
        engine_id: &str,
        assistant_session_id: &str,
        external_session_id: &str,
        directory: &str,
    ) -> Result<()> {
        if engine_id.trim().is_empty()
            || assistant_session_id.trim().is_empty()
            || external_session_id.trim().is_empty()
        {
            bail!("engine, assistant and external session ids must not be empty");
        }
        let now = Utc::now().to_rfc3339();
        let connection = self.lock();
        connection.execute(
            "INSERT INTO engine_sessions
                 (engine_id, assistant_session_id, external_session_id, directory, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)
             ON CONFLICT(engine_id, assistant_session_id) DO UPDATE SET
                 external_session_id = excluded.external_session_id,
                 directory = excluded.directory,
                 updated_at = excluded.updated_at",
            params![engine_id, assistant_session_id, external_session_id, directory, now],
        )?;
        Ok(())
    }

    /// Returns the OpenCode session bound to one fnscope conversation, when any.
    pub fn opencode_session_id(&self, assistant_session_id: &str) -> Result<Option<String>> {
        self.engine_session_id("opencode", assistant_session_id)
    }

    /// Binds one fnscope conversation to its OpenCode session (legacy wrapper).
    pub fn set_opencode_session(
        &self,
        assistant_session_id: &str,
        opencode_session_id: &str,
        directory: &str,
    ) -> Result<()> {
        self.set_engine_session(
            "opencode",
            assistant_session_id,
            opencode_session_id,
            directory,
        )
    }

    /// Reads one archived message by its session-local seq.
    pub fn get_assistant_message(
        &self,
        session_id: &str,
        seq: i64,
    ) -> Result<Option<AssistantMessage>> {
        let connection = self.lock();
        Ok(connection
            .query_row(
                "SELECT id, session_id, seq, role, content, status, actions_json, source_msg_id,
                        reply_to_seq, reply_snippet, model, usage_json, duration_ms,
                        created_at, origin
                 FROM assistant_messages WHERE session_id = ?1 AND seq = ?2",
                params![session_id, seq],
                map_assistant_message,
            )
            .optional()?)
    }

    /// Creates one durable scope, or returns the existing row for the same id.
    ///
    /// Scope ids are `s<assistantSeq>` for primary turns and `s<parent>.<k>` for children.
    #[allow(clippy::too_many_arguments)]
    pub fn open_agent_scope(
        &self,
        scope_id: &str,
        session_id: &str,
        assistant_seq: i64,
        parent_scope_id: Option<&str>,
        mode: &str,
        title: &str,
    ) -> Result<AgentScope> {
        if scope_id.trim().is_empty() {
            bail!("scope id must not be empty");
        }
        if !matches!(mode, "plan" | "build" | "orchestrator") {
            bail!("unknown agent mode: {mode}");
        }
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let now = Utc::now().to_rfc3339();
        // Scope ids are per-session (`s2` in every project). Reusing an id starts
        // a new turn in that session only; other sessions keep their own rows.
        transaction.execute(
            "DELETE FROM agent_events WHERE session_id = ?1 AND scope_id = ?2",
            params![session_id, scope_id],
        )?;
        transaction.execute(
            "DELETE FROM agent_traces WHERE session_id = ?1 AND scope_id = ?2",
            params![session_id, scope_id],
        )?;
        transaction.execute(
            "INSERT INTO agent_scopes
                 (session_id, id, assistant_seq, parent_scope_id, mode, status, title,
                  opened_at, sealed_at, seal_reason)
             VALUES (?1, ?2, ?3, ?4, ?5, 'open', ?6, ?7, NULL, NULL)
             ON CONFLICT(session_id, id) DO UPDATE SET
                assistant_seq = excluded.assistant_seq,
                parent_scope_id = excluded.parent_scope_id,
                mode = excluded.mode,
                status = 'open',
                title = excluded.title,
                opened_at = excluded.opened_at,
                sealed_at = NULL,
                seal_reason = NULL",
            params![
                session_id,
                scope_id,
                assistant_seq,
                parent_scope_id,
                mode,
                title,
                &now
            ],
        )?;
        let scope = transaction
            .query_row(
                "SELECT id, session_id, assistant_seq, parent_scope_id, mode, status, title,
                        opened_at, sealed_at, seal_reason
                 FROM agent_scopes WHERE session_id = ?1 AND id = ?2",
                params![session_id, scope_id],
                map_agent_scope,
            )
            .optional()?
            .context("agent scope disappeared during open")?;
        transaction.commit()?;
        Ok(scope)
    }

    /// Persists one "Always" allow rule for a session and tool pattern.
    pub fn add_agent_permission_rule(
        &self,
        session_id: &str,
        tool: &str,
        pattern: &str,
    ) -> Result<()> {
        if tool.trim().is_empty() || pattern.trim().is_empty() {
            bail!("permission rule tool and pattern must not be empty");
        }
        let connection = self.lock();
        connection.execute(
            "INSERT OR REPLACE INTO agent_permission_rules
                 (session_id, tool, pattern, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![session_id, tool, pattern, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    /// Reads every persisted allow rule for one session.
    pub fn list_agent_permission_rules(&self, session_id: &str) -> Result<Vec<(String, String)>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT tool, pattern FROM agent_permission_rules
             WHERE session_id = ?1 ORDER BY tool, pattern",
        )?;
        let rows = statement.query_map([session_id], |row| Ok((row.get(0)?, row.get(1)?)))?;
        let mut rules = Vec::new();
        for row in rows {
            rules.push(row?);
        }
        Ok(rules)
    }

    /// Removes every persisted allow rule for one session.
    pub fn clear_agent_permission_rules(&self, session_id: &str) -> Result<()> {
        let connection = self.lock();
        connection.execute(
            "DELETE FROM agent_permission_rules WHERE session_id = ?1",
            [session_id],
        )?;
        Ok(())
    }

    /// Registers one session in a project's session tree, upserting by owner key.
    ///
    /// A row with the same `(project_scope_id, owner_key)` keeps its id and
    /// creation instant; only its mutable fields are refreshed. An empty id is
    /// filled with a generated `fs_<hex>` value.
    pub fn register_agent_session(&self, session: &AgentSession) -> Result<AgentSession> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let now = Utc::now().to_rfc3339();
        if let Some(owner_key) = session.owner_key.as_deref() {
            let changed = transaction.execute(
                "UPDATE agent_sessions
                 SET label = ?3,
                     interaction_mode = ?4,
                     model = ?5,
                     thinking = ?6,
                     status = ?7,
                     external_session_id = ?8,
                     event_scope_id = ?9,
                     updated_at = ?10
                 WHERE project_scope_id = ?1 AND owner_key = ?2",
                params![
                    &session.project_scope_id,
                    owner_key,
                    &session.label,
                    &session.interaction_mode,
                    &session.model,
                    &session.thinking,
                    &session.status,
                    &session.external_session_id,
                    &session.event_scope_id,
                    &now
                ],
            )?;
            if changed > 0 {
                let stored = transaction
                    .query_row(
                        "SELECT id, project_scope_id, session_kind, parent_session_id,
                                parent_action_id, owner_key, engine_id, external_session_id,
                                event_scope_id, label, interaction_mode, model, thinking,
                                status, created_at, updated_at
                         FROM agent_sessions
                         WHERE project_scope_id = ?1 AND owner_key = ?2",
                        params![&session.project_scope_id, owner_key],
                        map_agent_session,
                    )
                    .optional()?
                    .context("agent session disappeared during register")?;
                transaction.commit()?;
                return Ok(stored);
            }
        }
        let id = if session.id.trim().is_empty() {
            new_assistant_id("fs")
        } else {
            session.id.clone()
        };
        transaction.execute(
            "INSERT INTO agent_sessions
                 (id, project_scope_id, session_kind, parent_session_id, parent_action_id,
                  owner_key, engine_id, external_session_id, event_scope_id, label,
                  interaction_mode, model, thinking, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
            params![
                &id,
                &session.project_scope_id,
                &session.session_kind,
                &session.parent_session_id,
                &session.parent_action_id,
                &session.owner_key,
                &session.engine_id,
                &session.external_session_id,
                &session.event_scope_id,
                &session.label,
                &session.interaction_mode,
                &session.model,
                &session.thinking,
                &session.status,
                &session.created_at,
                &session.updated_at
            ],
        )?;
        let stored = transaction
            .query_row(
                "SELECT id, project_scope_id, session_kind, parent_session_id, parent_action_id,
                        owner_key, engine_id, external_session_id, event_scope_id, label,
                        interaction_mode, model, thinking, status, created_at, updated_at
                 FROM agent_sessions WHERE project_scope_id = ?1 AND id = ?2",
                params![&session.project_scope_id, &id],
                map_agent_session,
            )
            .optional()?
            .context("agent session disappeared during register")?;
        transaction.commit()?;
        Ok(stored)
    }

    /// Deletes one project's agent session row for an owner key, when it exists.
    pub fn delete_agent_session_by_owner(
        &self,
        project_scope_id: &str,
        owner_key: &str,
    ) -> Result<bool> {
        let connection = self.lock();
        let deleted = connection.execute(
            "DELETE FROM agent_sessions WHERE project_scope_id = ?1 AND owner_key = ?2",
            params![project_scope_id, owner_key],
        )?;
        Ok(deleted > 0)
    }

    /// Lists a project's sessions with the main session first, then created_at ascending.
    pub fn list_agent_sessions(&self, project_scope_id: &str) -> Result<Vec<AgentSession>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, project_scope_id, session_kind, parent_session_id, parent_action_id,
                    owner_key, engine_id, external_session_id, event_scope_id, label,
                    interaction_mode, model, thinking, status, created_at, updated_at
             FROM agent_sessions
             WHERE project_scope_id = ?1
             ORDER BY CASE WHEN session_kind = 'main' THEN 0 ELSE 1 END, created_at ASC",
        )?;
        let rows = statement.query_map([project_scope_id], map_agent_session)?;
        let mut sessions = Vec::new();
        for row in rows {
            sessions.push(row?);
        }
        Ok(sessions)
    }

    /// Reads one session from a project's tree by id.
    pub fn get_agent_session(
        &self,
        project_scope_id: &str,
        id: &str,
    ) -> Result<Option<AgentSession>> {
        let connection = self.lock();
        Ok(connection
            .query_row(
                "SELECT id, project_scope_id, session_kind, parent_session_id, parent_action_id,
                        owner_key, engine_id, external_session_id, event_scope_id, label,
                        interaction_mode, model, thinking, status, created_at, updated_at
                 FROM agent_sessions WHERE project_scope_id = ?1 AND id = ?2",
                params![project_scope_id, id],
                map_agent_session,
            )
            .optional()?)
    }

    /// Updates only the named mutable fields of one session and stamps `updated_at`.
    #[allow(clippy::too_many_arguments)]
    pub fn update_agent_session(
        &self,
        project_scope_id: &str,
        id: &str,
        status: Option<&str>,
        label: Option<&str>,
        external_session_id: Option<&str>,
        event_scope_id: Option<&str>,
    ) -> Result<()> {
        let connection = self.lock();
        let now = Utc::now().to_rfc3339();
        let changed = connection.execute(
            "UPDATE agent_sessions
             SET status = COALESCE(?3, status),
                 label = COALESCE(?4, label),
                 external_session_id = COALESCE(?5, external_session_id),
                 event_scope_id = COALESCE(?6, event_scope_id),
                 updated_at = ?7
             WHERE project_scope_id = ?1 AND id = ?2",
            params![
                project_scope_id,
                id,
                status,
                label,
                external_session_id,
                event_scope_id,
                now
            ],
        )?;
        if changed == 0 {
            bail!("unknown agent session: {id} in {project_scope_id}");
        }
        Ok(())
    }

    /// Inserts one watcher profile, filling an empty id and empty timestamps.
    pub fn create_watcher_profile(&self, profile: &WatcherProfile) -> Result<WatcherProfile> {
        let mut profile = profile.clone();
        if profile.id.trim().is_empty() {
            profile.id = new_assistant_id("wat");
        }
        let now = Utc::now().to_rfc3339();
        if profile.created_at.trim().is_empty() {
            profile.created_at = now.clone();
        }
        if profile.updated_at.trim().is_empty() {
            profile.updated_at = now;
        }
        let connection = self.lock();
        connection.execute(
            "INSERT INTO watcher_profiles
                 (id, name, enabled, engine_id, model, thinking, instructions,
                  allowed_tools_json, mode, countdown_seconds, presence_aware,
                  max_consecutive_turns, session_policy, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                &profile.id,
                &profile.name,
                profile.enabled as i64,
                &profile.engine_id,
                &profile.model,
                &profile.thinking,
                &profile.instructions,
                &profile.allowed_tools_json,
                &profile.mode,
                profile.countdown_seconds,
                profile.presence_aware as i64,
                profile.max_consecutive_turns,
                &profile.session_policy,
                &profile.created_at,
                &profile.updated_at,
            ],
        )?;
        Ok(profile)
    }

    /// Lists every watcher profile, oldest first.
    pub fn list_watcher_profiles(&self) -> Result<Vec<WatcherProfile>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, name, enabled, engine_id, model, thinking, instructions,
                    allowed_tools_json, mode, countdown_seconds, presence_aware,
                    max_consecutive_turns, session_policy, created_at, updated_at
             FROM watcher_profiles
             ORDER BY created_at ASC, id ASC",
        )?;
        let rows = statement.query_map([], map_watcher_profile)?;
        let mut profiles = Vec::new();
        for row in rows {
            profiles.push(row?);
        }
        Ok(profiles)
    }

    /// Reads one watcher profile, or `None` when the id is unknown.
    pub fn get_watcher_profile(&self, id: &str) -> Result<Option<WatcherProfile>> {
        let connection = self.lock();
        Ok(connection
            .query_row(
                "SELECT id, name, enabled, engine_id, model, thinking, instructions,
                        allowed_tools_json, mode, countdown_seconds, presence_aware,
                        max_consecutive_turns, session_policy, created_at, updated_at
                 FROM watcher_profiles WHERE id = ?1",
                [id],
                map_watcher_profile,
            )
            .optional()?)
    }

    /// Updates only the named mutable fields of one profile and stamps `updated_at`.
    #[allow(clippy::too_many_arguments)]
    pub fn update_watcher_profile(
        &self,
        id: &str,
        name: Option<&str>,
        enabled: Option<bool>,
        engine_id: Option<&str>,
        model: Option<&str>,
        thinking: Option<&str>,
        instructions: Option<&str>,
        allowed_tools_json: Option<&str>,
        mode: Option<&str>,
        countdown_seconds: Option<i64>,
        presence_aware: Option<bool>,
        max_consecutive_turns: Option<i64>,
    ) -> Result<()> {
        let connection = self.lock();
        let now = Utc::now().to_rfc3339();
        let changed = connection.execute(
            "UPDATE watcher_profiles
             SET name = COALESCE(?2, name),
                 enabled = COALESCE(?3, enabled),
                 engine_id = COALESCE(?4, engine_id),
                 model = CASE
                     WHEN ?5 IS NULL THEN model
                     WHEN TRIM(?5) = '' THEN NULL
                     ELSE TRIM(?5)
                 END,
                 thinking = CASE
                     WHEN ?6 IS NULL THEN thinking
                     WHEN TRIM(?6) = '' THEN NULL
                     ELSE TRIM(?6)
                 END,
                 instructions = COALESCE(?7, instructions),
                 allowed_tools_json = COALESCE(?8, allowed_tools_json),
                 mode = COALESCE(?9, mode),
                 countdown_seconds = COALESCE(?10, countdown_seconds),
                 presence_aware = COALESCE(?11, presence_aware),
                 max_consecutive_turns = COALESCE(?12, max_consecutive_turns),
                 updated_at = ?13
             WHERE id = ?1",
            params![
                id,
                name,
                enabled.map(|value| value as i64),
                engine_id,
                model,
                thinking,
                instructions,
                allowed_tools_json,
                mode,
                countdown_seconds,
                presence_aware.map(|value| value as i64),
                max_consecutive_turns,
                now,
            ],
        )?;
        if changed == 0 {
            bail!("unknown watcher profile: {id}");
        }
        Ok(())
    }

    /// Deletes one watcher profile; an unknown id is a no-op.
    pub fn delete_watcher_profile(&self, id: &str) -> Result<()> {
        let connection = self.lock();
        connection.execute("DELETE FROM watcher_profiles WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Enables or disables one watcher for a project, keeping its other state.
    pub fn set_watcher_scope_enabled(
        &self,
        project_scope_id: &str,
        watcher_id: &str,
        enabled: bool,
    ) -> Result<()> {
        let connection = self.lock();
        let now = Utc::now().to_rfc3339();
        connection.execute(
            "INSERT INTO watcher_scope_state
                 (project_scope_id, watcher_id, enabled, last_session_id,
                  consecutive_turns, last_finding, updated_at)
             VALUES (?1, ?2, ?3, NULL, 0, NULL, ?4)
             ON CONFLICT(project_scope_id, watcher_id) DO UPDATE SET
                 enabled = excluded.enabled,
                 updated_at = excluded.updated_at",
            params![project_scope_id, watcher_id, enabled as i64, now],
        )?;
        Ok(())
    }

    /// Clears a watcher's mapped session and turn counter for one project.
    pub fn reset_watcher_scope_state(
        &self,
        project_scope_id: &str,
        watcher_id: &str,
    ) -> Result<()> {
        let connection = self.lock();
        let now = Utc::now().to_rfc3339();
        connection.execute(
            "INSERT INTO watcher_scope_state
                 (project_scope_id, watcher_id, enabled, last_session_id,
                  consecutive_turns, last_finding, updated_at)
             VALUES (?1, ?2, 0, NULL, 0, NULL, ?3)
             ON CONFLICT(project_scope_id, watcher_id) DO UPDATE SET
                 last_session_id = NULL,
                 consecutive_turns = 0,
                 last_finding = NULL,
                 updated_at = excluded.updated_at",
            params![project_scope_id, watcher_id, now],
        )?;
        Ok(())
    }

    /// Records one executed watcher turn in a project without changing enablement.
    ///
    /// Creates the state row enabled when it is absent; an existing row keeps its
    /// enabled flag and only refreshes the mapped session, counter and last finding.
    pub fn record_watcher_scope_run(
        &self,
        project_scope_id: &str,
        watcher_id: &str,
        last_session_id: Option<&str>,
        consecutive_turns: i64,
        last_finding: Option<&str>,
    ) -> Result<()> {
        let connection = self.lock();
        let now = Utc::now().to_rfc3339();
        connection.execute(
            "INSERT INTO watcher_scope_state
                 (project_scope_id, watcher_id, enabled, last_session_id,
                  consecutive_turns, last_finding, updated_at)
             VALUES (?1, ?2, 1, ?3, ?4, ?5, ?6)
             ON CONFLICT(project_scope_id, watcher_id) DO UPDATE SET
                 last_session_id = excluded.last_session_id,
                 consecutive_turns = excluded.consecutive_turns,
                 last_finding = excluded.last_finding,
                 updated_at = excluded.updated_at",
            params![
                project_scope_id,
                watcher_id,
                last_session_id,
                consecutive_turns,
                last_finding,
                now
            ],
        )?;
        Ok(())
    }

    /// Records one manual watcher check without granting project enablement.
    ///
    /// A missing state row is created disabled; an existing row keeps its
    /// enabled flag and only refreshes the mapped session, counter and finding.
    pub fn record_watcher_manual_run(
        &self,
        project_scope_id: &str,
        watcher_id: &str,
        last_session_id: Option<&str>,
        consecutive_turns: i64,
        last_finding: Option<&str>,
    ) -> Result<()> {
        let connection = self.lock();
        let now = Utc::now().to_rfc3339();
        connection.execute(
            "INSERT INTO watcher_scope_state
                 (project_scope_id, watcher_id, enabled, last_session_id,
                  consecutive_turns, last_finding, updated_at)
             VALUES (?1, ?2, 0, ?3, ?4, ?5, ?6)
             ON CONFLICT(project_scope_id, watcher_id) DO UPDATE SET
                 last_session_id = excluded.last_session_id,
                 consecutive_turns = excluded.consecutive_turns,
                 last_finding = excluded.last_finding,
                 updated_at = excluded.updated_at",
            params![
                project_scope_id,
                watcher_id,
                last_session_id,
                consecutive_turns,
                last_finding,
                now
            ],
        )?;
        Ok(())
    }

    /// Creates one queued/running durable turn row and returns it.
    pub fn create_turn(
        &self,
        project_scope_id: &str,
        owner_key: &str,
        origin: Option<&str>,
        owner_kind: &str,
        status: &str,
    ) -> Result<TurnRecord> {
        let owner_key = owner_key.trim();
        if owner_key.is_empty() {
            bail!("turn owner_key must not be empty");
        }
        if !matches!(
            status,
            "queued" | "running" | "completed" | "interrupted" | "failed" | "cancelled"
        ) {
            bail!("unknown turn status: {status}");
        }
        let id = new_assistant_id("trn");
        let now = Utc::now().to_rfc3339();
        let started_at = (status == "running").then(|| now.clone());
        let connection = self.lock();
        connection.execute(
            "INSERT INTO turns
                 (id, project_scope_id, owner_key, origin, owner_kind, status,
                  queued_at, started_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?7)",
            params![
                &id,
                project_scope_id,
                owner_key,
                origin,
                owner_kind,
                status,
                &now,
                started_at.as_deref()
            ],
        )?;
        Ok(TurnRecord {
            id,
            project_scope_id: project_scope_id.to_owned(),
            owner_key: owner_key.to_owned(),
            origin: origin.map(str::to_owned),
            owner_kind: owner_kind.to_owned(),
            status: status.to_owned(),
            queued_at: now.clone(),
            started_at,
            finished_at: None,
            assistant_session_id: None,
            user_seq: None,
            assistant_seq: None,
            scope_id: None,
            error: None,
            updated_at: now,
        })
    }

    /// Reads one turn by id.
    pub fn get_turn(&self, id: &str) -> Result<Option<TurnRecord>> {
        let connection = self.lock();
        Ok(connection
            .query_row(
                "SELECT id, project_scope_id, owner_key, origin, owner_kind, status,
                        queued_at, started_at, finished_at, assistant_session_id,
                        user_seq, assistant_seq, scope_id, error, updated_at
                 FROM turns WHERE id = ?1",
                [id],
                map_turn_record,
            )
            .optional()?)
    }

    /// Updates a turn's lifecycle status and stamps start/finish instants.
    pub fn update_turn_status(&self, id: &str, status: &str, error: Option<&str>) -> Result<()> {
        if !matches!(
            status,
            "queued" | "running" | "completed" | "interrupted" | "failed" | "cancelled"
        ) {
            bail!("unknown turn status: {status}");
        }
        let connection = self.lock();
        let now = Utc::now().to_rfc3339();
        let terminal = matches!(status, "completed" | "interrupted" | "failed" | "cancelled");
        let changed = connection.execute(
            "UPDATE turns SET
                 status = ?2,
                 started_at = CASE WHEN ?2 = 'running' THEN COALESCE(started_at, ?3) ELSE started_at END,
                 finished_at = CASE WHEN ?4 THEN COALESCE(finished_at, ?3) ELSE finished_at END,
                 error = COALESCE(?5, error),
                 updated_at = ?3
             WHERE id = ?1",
            params![id, status, &now, terminal as i64, error],
        )?;
        if changed == 0 {
            bail!("unknown turn: {id}");
        }
        Ok(())
    }

    /// Binds a turn to its archived assistant session, message seqs and scope.
    pub fn bind_turn(
        &self,
        id: &str,
        assistant_session_id: &str,
        user_seq: i64,
        assistant_seq: i64,
        scope_id: &str,
    ) -> Result<()> {
        let connection = self.lock();
        let now = Utc::now().to_rfc3339();
        let changed = connection.execute(
            "UPDATE turns SET
                 assistant_session_id = ?2,
                 user_seq = ?3,
                 assistant_seq = ?4,
                 scope_id = ?5,
                 updated_at = ?6
             WHERE id = ?1",
            params![
                id,
                assistant_session_id,
                user_seq,
                assistant_seq,
                scope_id,
                &now
            ],
        )?;
        if changed == 0 {
            bail!("unknown turn: {id}");
        }
        Ok(())
    }

    /// Lists a project's turns oldest-first for diagnostics and tests.
    pub fn list_turns(&self, project_scope_id: &str) -> Result<Vec<TurnRecord>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, project_scope_id, owner_key, origin, owner_kind, status,
                    queued_at, started_at, finished_at, assistant_session_id,
                    user_seq, assistant_seq, scope_id, error, updated_at
             FROM turns WHERE project_scope_id = ?1
             ORDER BY queued_at ASC, id ASC",
        )?;
        let rows = statement.query_map([project_scope_id], map_turn_record)?;
        let mut turns = Vec::new();
        for row in rows {
            turns.push(row?);
        }
        Ok(turns)
    }

    /// Finds the turn that owns one archived scope, falling back to its parent scope.
    pub fn turn_for_scope(
        &self,
        assistant_session_id: &str,
        scope_id: &str,
    ) -> Result<Option<TurnRecord>> {
        let connection = self.lock();
        let read = |candidate: &str| -> Result<Option<TurnRecord>> {
            Ok(connection
                .query_row(
                    "SELECT id, project_scope_id, owner_key, origin, owner_kind, status,
                            queued_at, started_at, finished_at, assistant_session_id,
                            user_seq, assistant_seq, scope_id, error, updated_at
                     FROM turns WHERE assistant_session_id = ?1 AND scope_id = ?2
                     ORDER BY queued_at DESC, id DESC LIMIT 1",
                    params![assistant_session_id, candidate],
                    map_turn_record,
                )
                .optional()?)
        };
        if let Some(turn) = read(scope_id)? {
            return Ok(Some(turn));
        }
        if let Some((parent, _)) = scope_id.split_once('.') {
            return read(parent);
        }
        Ok(None)
    }

    /// Marks turns left queued/running by a previous process as interrupted.
    pub fn interrupt_dangling_turns(&self) -> Result<usize> {
        let connection = self.lock();
        let now = Utc::now().to_rfc3339();
        let changed = connection.execute(
            "UPDATE turns SET
                 status = 'interrupted',
                 finished_at = COALESCE(finished_at, ?1),
                 error = COALESCE(error, 'server restarted while the turn was active'),
                 updated_at = ?1
             WHERE status IN ('queued', 'running')",
            params![&now],
        )?;
        Ok(changed)
    }

    /// Admits one durable pending human input into one session's inbox.
    pub fn admit_session_inbox(
        &self,
        assistant_session_id: &str,
        project_scope_id: &str,
        owner_key: &str,
        delivery: &str,
        text: &str,
        request_json: &str,
    ) -> Result<SessionInboxItem> {
        if !matches!(delivery, "queue" | "steer") {
            bail!("unknown session inbox delivery: {delivery}");
        }
        let owner_key = owner_key.trim();
        if owner_key.is_empty() {
            bail!("session inbox owner_key must not be empty");
        }
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let seq: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM session_inbox
             WHERE assistant_session_id = ?1",
            [assistant_session_id],
            |row| row.get(0),
        )?;
        let id = new_assistant_id("inb");
        let now = Utc::now().to_rfc3339();
        transaction.execute(
            "INSERT INTO session_inbox
                 (id, assistant_session_id, project_scope_id, owner_key, seq,
                  delivery, text, request_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
            params![
                &id,
                assistant_session_id,
                project_scope_id,
                owner_key,
                seq,
                delivery,
                text,
                request_json,
                &now
            ],
        )?;
        transaction.execute(
            "UPDATE assistant_sessions SET updated_at = ?2 WHERE id = ?1",
            params![assistant_session_id, &now],
        )?;
        transaction.commit()?;
        Ok(SessionInboxItem {
            id,
            assistant_session_id: assistant_session_id.to_owned(),
            project_scope_id: project_scope_id.to_owned(),
            owner_key: owner_key.to_owned(),
            seq,
            delivery: delivery.to_owned(),
            text: text.to_owned(),
            request_json: request_json.to_owned(),
            created_at: now.clone(),
            updated_at: now,
        })
    }

    /// Lists one session's pending inputs oldest-first.
    pub fn list_session_inbox(&self, assistant_session_id: &str) -> Result<Vec<SessionInboxItem>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, assistant_session_id, project_scope_id, owner_key, seq,
                    delivery, text, request_json, created_at, updated_at
             FROM session_inbox WHERE assistant_session_id = ?1
             ORDER BY seq ASC",
        )?;
        let rows = statement.query_map([assistant_session_id], map_session_inbox_item)?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }
        Ok(items)
    }

    /// Reads one pending input by id.
    pub fn get_session_inbox(&self, id: &str) -> Result<Option<SessionInboxItem>> {
        let connection = self.lock();
        Ok(connection
            .query_row(
                "SELECT id, assistant_session_id, project_scope_id, owner_key, seq,
                        delivery, text, request_json, created_at, updated_at
                 FROM session_inbox WHERE id = ?1",
                [id],
                map_session_inbox_item,
            )
            .optional()?)
    }

    /// Changes one pending input's delivery mode.
    pub fn update_session_inbox_delivery(
        &self,
        id: &str,
        delivery: &str,
    ) -> Result<Option<SessionInboxItem>> {
        if !matches!(delivery, "queue" | "steer") {
            bail!("unknown session inbox delivery: {delivery}");
        }
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let existing = transaction
            .query_row(
                "SELECT id, assistant_session_id, project_scope_id, owner_key, seq,
                        delivery, text, request_json, created_at, updated_at
                 FROM session_inbox WHERE id = ?1",
                [id],
                map_session_inbox_item,
            )
            .optional()?;
        let Some(mut item) = existing else {
            return Ok(None);
        };
        let now = Utc::now().to_rfc3339();
        transaction.execute(
            "UPDATE session_inbox SET delivery = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, delivery, &now],
        )?;
        transaction.commit()?;
        item.delivery = delivery.to_owned();
        item.updated_at = now;
        Ok(Some(item))
    }

    /// Removes one pending input without delivering it.
    pub fn cancel_session_inbox(&self, id: &str) -> Result<Option<SessionInboxItem>> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let existing = transaction
            .query_row(
                "SELECT id, assistant_session_id, project_scope_id, owner_key, seq,
                        delivery, text, request_json, created_at, updated_at
                 FROM session_inbox WHERE id = ?1",
                [id],
                map_session_inbox_item,
            )
            .optional()?;
        if existing.is_some() {
            transaction.execute("DELETE FROM session_inbox WHERE id = ?1", [id])?;
        }
        transaction.commit()?;
        Ok(existing)
    }

    /// Consumes the next deliverable pending input for a session: steers first, then queue FIFO.
    pub fn promote_session_inbox(
        &self,
        assistant_session_id: &str,
    ) -> Result<Option<SessionInboxItem>> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let next = transaction
            .query_row(
                "SELECT id, assistant_session_id, project_scope_id, owner_key, seq,
                        delivery, text, request_json, created_at, updated_at
                 FROM session_inbox WHERE assistant_session_id = ?1
                 ORDER BY CASE delivery WHEN 'steer' THEN 0 ELSE 1 END, seq ASC
                 LIMIT 1",
                [assistant_session_id],
                map_session_inbox_item,
            )
            .optional()?;
        if let Some(item) = next.as_ref() {
            transaction.execute("DELETE FROM session_inbox WHERE id = ?1", [&item.id])?;
        }
        transaction.commit()?;
        Ok(next)
    }

    /// Sessions that still have durable pending inbox rows, newest activity first.
    pub fn pending_session_inbox_sessions(&self) -> Result<Vec<AssistantSession>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT DISTINCT s.id, s.scope_id, s.owner_key, s.culture_notes,
                    s.compaction_mode, s.token_ceiling, s.focus_seq, s.created_at, s.updated_at
             FROM assistant_sessions s
             JOIN session_inbox i ON i.assistant_session_id = s.id
             ORDER BY s.updated_at DESC, s.id ASC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(AssistantSession {
                id: row.get(0)?,
                scope_id: row.get(1)?,
                owner_key: row.get(2)?,
                culture_notes: row.get(3)?,
                compaction_mode: row.get(4)?,
                token_ceiling: row.get(5)?,
                focus_seq: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            })
        })?;
        let mut sessions = Vec::new();
        for row in rows {
            sessions.push(row?);
        }
        Ok(sessions)
    }

    /// Resets every watcher's consecutive-turn counter for one project.
    ///
    /// A human turn starts a fresh run streak, so `max_consecutive_turns` only
    /// caps automatic continuations that happened without human activity.
    pub fn reset_watcher_turns_for_project(&self, project_scope_id: &str) -> Result<()> {
        let connection = self.lock();
        let now = Utc::now().to_rfc3339();
        connection.execute(
            "UPDATE watcher_scope_state
             SET consecutive_turns = 0, updated_at = ?2
             WHERE project_scope_id = ?1 AND consecutive_turns != 0",
            params![project_scope_id, now],
        )?;
        Ok(())
    }

    /// Lists one project's watcher states, ordered by watcher id.
    pub fn list_watcher_scope_states(
        &self,
        project_scope_id: &str,
    ) -> Result<Vec<WatcherScopeState>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT project_scope_id, watcher_id, enabled, last_session_id,
                    consecutive_turns, last_finding, updated_at
             FROM watcher_scope_state
             WHERE project_scope_id = ?1
             ORDER BY watcher_id ASC",
        )?;
        let rows = statement.query_map([project_scope_id], map_watcher_scope_state)?;
        let mut states = Vec::new();
        for row in rows {
            states.push(row?);
        }
        Ok(states)
    }

    /// Reads one watcher's state inside a project, or `None` when absent.
    pub fn get_watcher_scope_state(
        &self,
        project_scope_id: &str,
        watcher_id: &str,
    ) -> Result<Option<WatcherScopeState>> {
        let connection = self.lock();
        Ok(connection
            .query_row(
                "SELECT project_scope_id, watcher_id, enabled, last_session_id,
                        consecutive_turns, last_finding, updated_at
                 FROM watcher_scope_state
                 WHERE project_scope_id = ?1 AND watcher_id = ?2",
                params![project_scope_id, watcher_id],
                map_watcher_scope_state,
            )
            .optional()?)
    }

    /// Inserts findings or refreshes them by key, reopening any resolved row.
    ///
    /// Returns the number of findings written. An existing row keeps its
    /// `created_at`; only severity, title and detail are replaced.
    pub fn upsert_open_findings(
        &self,
        project_scope_id: &str,
        watcher_id: &str,
        findings: &[OpenFinding],
    ) -> Result<usize> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let now = Utc::now().to_rfc3339();
        let mut written = 0;
        for finding in findings {
            let created_at = if finding.created_at.trim().is_empty() {
                now.clone()
            } else {
                finding.created_at.clone()
            };
            transaction.execute(
                "INSERT INTO open_findings
                     (project_scope_id, watcher_id, finding_key, severity, title, detail,
                      created_at, resolved_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL)
                 ON CONFLICT(project_scope_id, watcher_id, finding_key) DO UPDATE SET
                     severity = excluded.severity,
                     title = excluded.title,
                     detail = excluded.detail,
                     resolved_at = NULL",
                params![
                    project_scope_id,
                    watcher_id,
                    &finding.finding_key,
                    &finding.severity,
                    &finding.title,
                    &finding.detail,
                    created_at,
                ],
            )?;
            written += 1;
        }
        transaction.commit()?;
        Ok(written)
    }

    /// Lists unresolved findings for a project, newest first.
    ///
    /// `watcher_id` narrows the list to one watcher; `None` spans all watchers.
    pub fn list_open_findings(
        &self,
        project_scope_id: &str,
        watcher_id: Option<&str>,
    ) -> Result<Vec<OpenFinding>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT project_scope_id, watcher_id, finding_key, severity, title, detail,
                    created_at, resolved_at
             FROM open_findings
             WHERE project_scope_id = ?1
               AND resolved_at IS NULL
               AND (?2 IS NULL OR watcher_id = ?2)
             ORDER BY created_at DESC, finding_key ASC",
        )?;
        let rows = statement.query_map(params![project_scope_id, watcher_id], map_open_finding)?;
        let mut findings = Vec::new();
        for row in rows {
            findings.push(row?);
        }
        Ok(findings)
    }

    /// Marks one finding resolved; returns false when it was missing or already resolved.
    pub fn resolve_open_finding(
        &self,
        project_scope_id: &str,
        watcher_id: &str,
        key: &str,
    ) -> Result<bool> {
        let connection = self.lock();
        let now = Utc::now().to_rfc3339();
        let changed = connection.execute(
            "UPDATE open_findings
             SET resolved_at = ?4
             WHERE project_scope_id = ?1 AND watcher_id = ?2 AND finding_key = ?3
               AND resolved_at IS NULL",
            params![project_scope_id, watcher_id, key, now],
        )?;
        Ok(changed > 0)
    }

    /// Replaces the workspace-wide breadcrumb index after one linking pass.
    pub fn replace_symbol_breadcrumbs(&self, rows: &[SymbolBreadcrumb]) -> Result<()> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        transaction.execute("DELETE FROM symbol_breadcrumbs", [])?;
        {
            let mut statement = transaction.prepare(
                "INSERT INTO symbol_breadcrumbs
                     (root, scope_id, symbol_name, def_file, def_line, visibility, kind,
                      caller_file, caller_scope_id, caller_root, caller_line, caller_name,
                      caller_id, preview, detail, untrusted_boundary, boundary_kind)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
            )?;
            for row in rows {
                statement.execute(params![
                    &row.root,
                    &row.scope_id,
                    &row.symbol,
                    &row.def_file,
                    row.def_line as i64,
                    &row.visibility,
                    &row.kind,
                    row.caller_file.as_deref(),
                    row.caller_scope_id.as_deref(),
                    row.caller_root.as_deref(),
                    row.caller_line.map(|line| line as i64),
                    row.caller_name.as_deref(),
                    row.caller_id.as_deref(),
                    row.preview.as_deref(),
                    row.detail.as_deref(),
                    i64::from(row.untrusted_boundary),
                    row.boundary_kind.as_deref(),
                ])?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    /// Reads breadcrumbs for one symbol, optionally narrowed to a file.
    pub fn symbol_breadcrumbs(
        &self,
        symbol: &str,
        file: Option<&str>,
    ) -> Result<Vec<SymbolBreadcrumb>> {
        let connection = self.lock();
        let mut rows = Vec::new();
        if let Some(file) = file.filter(|value| !value.trim().is_empty()) {
            let mut statement = connection.prepare(
                "SELECT root, scope_id, symbol_name, def_file, def_line, visibility, kind,
                        caller_file, caller_scope_id, caller_root, caller_line, caller_name,
                        caller_id, preview, detail, untrusted_boundary, boundary_kind
                 FROM symbol_breadcrumbs
                 WHERE symbol_name = ?1 AND (def_file = ?2 OR caller_file = ?2)
                 ORDER BY kind, caller_file, caller_line
                 LIMIT 400",
            )?;
            for row in statement.query_map(params![symbol, file], map_symbol_breadcrumb)? {
                rows.push(row?);
            }
        } else {
            let mut statement = connection.prepare(
                "SELECT root, scope_id, symbol_name, def_file, def_line, visibility, kind,
                        caller_file, caller_scope_id, caller_root, caller_line, caller_name,
                        caller_id, preview, detail, untrusted_boundary, boundary_kind
                 FROM symbol_breadcrumbs
                 WHERE symbol_name = ?1
                 ORDER BY kind, caller_file, caller_line
                 LIMIT 400",
            )?;
            for row in statement.query_map([symbol], map_symbol_breadcrumb)? {
                rows.push(row?);
            }
        }
        Ok(rows)
    }

    /// Every inbound caller for a definition file, used by the impact check.
    pub fn inbound_breadcrumbs(&self, file: &str) -> Result<Vec<SymbolBreadcrumb>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT root, scope_id, symbol_name, def_file, def_line, visibility, kind,
                    caller_file, caller_scope_id, caller_root, caller_line, caller_name,
                    caller_id, preview, detail, untrusted_boundary, boundary_kind
             FROM symbol_breadcrumbs
             WHERE def_file = ?1 AND kind IN ('caller', 'indirect', 'test')
             ORDER BY symbol_name, caller_file, caller_line
             LIMIT 400",
        )?;
        let mut rows = Vec::new();
        for row in statement.query_map([file], map_symbol_breadcrumb)? {
            rows.push(row?);
        }
        Ok(rows)
    }

    /// Reads one scope by session and id.
    pub fn get_agent_scope(&self, session_id: &str, scope_id: &str) -> Result<Option<AgentScope>> {
        let connection = self.lock();
        Ok(connection
            .query_row(
                "SELECT id, session_id, assistant_seq, parent_scope_id, mode, status, title,
                        opened_at, sealed_at, seal_reason
                 FROM agent_scopes WHERE session_id = ?1 AND id = ?2",
                params![session_id, scope_id],
                map_agent_scope,
            )
            .optional()?)
    }

    /// Seals one session's scope with a final reason; sealing an already sealed scope is a no-op.
    pub fn seal_agent_scope(
        &self,
        session_id: &str,
        scope_id: &str,
        status: &str,
        reason: &str,
    ) -> Result<()> {
        if !matches!(status, "open" | "awaiting_approval" | "sealed") {
            bail!("unknown scope status: {status}");
        }
        if !matches!(
            reason,
            "final" | "cancelled" | "step_limit" | "error" | "permission_denied"
        ) {
            bail!("unknown seal reason: {reason}");
        }
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let now = Utc::now().to_rfc3339();
        let changed = transaction.execute(
            "UPDATE agent_scopes
             SET status = ?3, sealed_at = COALESCE(sealed_at, ?4), seal_reason = COALESCE(seal_reason, ?5)
             WHERE session_id = ?1 AND id = ?2",
            params![session_id, scope_id, status, &now, reason],
        )?;
        if changed == 0 {
            bail!("unknown agent scope: {scope_id}");
        }
        transaction.commit()?;
        Ok(())
    }

    /// Appends one event and allocates the next monotonic seq inside the session's scope.
    pub fn append_agent_event(
        &self,
        session_id: &str,
        scope_id: &str,
        kind: &str,
        call_id: Option<&str>,
        payload_json: &str,
    ) -> Result<AgentEvent> {
        if kind.trim().is_empty() {
            bail!("event kind must not be empty");
        }
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let seq: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM agent_events
             WHERE session_id = ?1 AND scope_id = ?2",
            params![session_id, scope_id],
            |row| row.get(0),
        )?;
        let id = new_assistant_id("ae");
        let now = Utc::now().to_rfc3339();
        transaction.execute(
            "INSERT INTO agent_events
                 (id, session_id, scope_id, seq, kind, call_id, payload_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                &id,
                session_id,
                scope_id,
                seq,
                kind,
                call_id,
                payload_json,
                &now
            ],
        )?;
        transaction.commit()?;
        Ok(AgentEvent {
            id,
            scope_id: scope_id.to_owned(),
            seq,
            kind: kind.to_owned(),
            call_id: call_id.map(str::to_owned),
            payload_json: payload_json.to_owned(),
            created_at: now,
        })
    }

    /// Lists one session scope's events after `after_seq` (0 means all), oldest first.
    pub fn list_agent_events(
        &self,
        session_id: &str,
        scope_id: &str,
        after_seq: i64,
    ) -> Result<Vec<AgentEvent>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, scope_id, seq, kind, call_id, payload_json, created_at
             FROM agent_events
             WHERE session_id = ?1 AND scope_id = ?2 AND seq > ?3
             ORDER BY seq ASC",
        )?;
        let rows =
            statement.query_map(params![session_id, scope_id, after_seq], map_agent_event)?;
        let mut events = Vec::new();
        for row in rows {
            events.push(row?);
        }
        Ok(events)
    }

    /// Appends one diagnostic trace row and allocates the next monotonic seq.
    pub fn append_agent_trace(
        &self,
        session_id: &str,
        scope_id: &str,
        stage: &str,
        message: &str,
        data_json: Option<&str>,
    ) -> Result<AgentTrace> {
        let stage = stage.trim();
        if stage.is_empty() {
            bail!("trace stage must not be empty");
        }
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let seq: i64 = transaction.query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM agent_traces
             WHERE session_id = ?1 AND scope_id = ?2",
            params![session_id, scope_id],
            |row| row.get(0),
        )?;
        let now = Utc::now().to_rfc3339();
        transaction.execute(
            "INSERT INTO agent_traces
                 (session_id, scope_id, seq, stage, message, data_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![session_id, scope_id, seq, stage, message, data_json, &now],
        )?;
        transaction.commit()?;
        Ok(AgentTrace {
            scope_id: scope_id.to_owned(),
            seq,
            stage: stage.to_owned(),
            message: message.to_owned(),
            data_json: data_json.map(str::to_owned),
            created_at: now,
        })
    }

    /// Lists one session scope's trace entries after `after_seq` (0 means all), oldest first.
    pub fn list_agent_traces(
        &self,
        session_id: &str,
        scope_id: &str,
        after_seq: i64,
    ) -> Result<Vec<AgentTrace>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT scope_id, seq, stage, message, data_json, created_at
             FROM agent_traces
             WHERE session_id = ?1 AND scope_id = ?2 AND seq > ?3
             ORDER BY seq ASC",
        )?;
        let rows = statement.query_map(params![session_id, scope_id, after_seq], |row| {
            Ok(AgentTrace {
                scope_id: row.get(0)?,
                seq: row.get(1)?,
                stage: row.get(2)?,
                message: row.get(3)?,
                data_json: row.get(4)?,
                created_at: row.get(5)?,
            })
        })?;
        let mut traces = Vec::new();
        for row in rows {
            traces.push(row?);
        }
        Ok(traces)
    }

    /// Latest `TasksUpdated` payload for one assistant session, across its scopes.
    ///
    /// The task list lives in the event log, not a table; the newest event is the
    /// checklist the next turn must carry forward instead of rebuilding it.
    pub fn latest_agent_tasks(&self, session_id: &str) -> Result<Option<String>> {
        let connection = self.lock();
        let payload = connection
            .query_row(
                "SELECT e.payload_json FROM agent_events e
                 JOIN agent_scopes s ON s.session_id = e.session_id AND s.id = e.scope_id
                 WHERE s.session_id = ?1 AND e.kind = 'TasksUpdated'
                 ORDER BY e.created_at DESC, e.seq DESC
                 LIMIT 1",
                [session_id],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        Ok(payload)
    }

    /// Returns every execution scope id archived under one project root.
    ///
    /// The server uses this before forgetting a project to remove that project's
    /// spill folders without touching another project that reused `s1`, `s2`, ...
    pub fn agent_scope_ids_for_root(&self, root: &Path) -> Result<Vec<String>> {
        let Ok(key) = canonical_root(root) else {
            return Ok(Vec::new());
        };
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT s.id FROM agent_scopes s
             JOIN assistant_sessions a ON a.id = s.session_id
             WHERE a.scope_id = ?1
             ORDER BY s.assistant_seq ASC, s.id ASC",
        )?;
        let rows = statement.query_map([&key], |row| row.get::<_, String>(0))?;
        let mut ids = Vec::new();
        for row in rows {
            ids.push(row?);
        }
        Ok(ids)
    }

    /// Removes one project and every child row, including tables without a foreign key.
    pub fn forget(&self, root: &Path) -> Result<bool> {
        let key = canonical_root(root)?;
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let project_id: Option<i64> = transaction
            .query_row("SELECT id FROM projects WHERE root = ?1", [&key], |row| {
                row.get(0)
            })
            .optional()?;
        let Some(project_id) = project_id else {
            return Ok(false);
        };
        for table in [
            "graph_function_changes",
            "graph_change_events",
            "change_blueprint_patches",
            "change_blueprints",
            "annotation_replies",
            "annotations",
            "type_definitions",
            "plan_patches",
            "plans",
            "goal_revisions",
            "goals",
            "skills",
            "project_goal_state",
            "function_schema_links",
            "fn_schema_edges",
            "draft_fn_steps",
            "draft_fn_inputs",
            "draft_functions",
            "schema_relations",
            "schema_fields",
            "schemas",
            "parameters",
            "steps",
            "callers",
            "errors",
            "return_fields",
            "blueprints",
            "functions",
        ] {
            transaction.execute(
                &format!("DELETE FROM {table} WHERE project_id = ?1"),
                [project_id],
            )?;
        }
        transaction.execute(
            "DELETE FROM agent_events
             WHERE session_id IN (SELECT id FROM assistant_sessions WHERE scope_id = ?1)",
            [&key],
        )?;
        transaction.execute(
            "DELETE FROM agent_traces
             WHERE session_id IN (SELECT id FROM assistant_sessions WHERE scope_id = ?1)",
            [&key],
        )?;
        transaction.execute(
            "DELETE FROM agent_scopes
             WHERE session_id IN (SELECT id FROM assistant_sessions WHERE scope_id = ?1)",
            [&key],
        )?;
        transaction.execute(
            "DELETE FROM agent_sessions WHERE project_scope_id = ?1",
            [&key],
        )?;
        transaction.execute(
            "DELETE FROM watcher_scope_state WHERE project_scope_id = ?1",
            [&key],
        )?;
        transaction.execute(
            "DELETE FROM open_findings WHERE project_scope_id = ?1",
            [&key],
        )?;
        transaction.execute("DELETE FROM turns WHERE project_scope_id = ?1", [&key])?;
        transaction.execute(
            "DELETE FROM session_inbox
             WHERE assistant_session_id IN (SELECT id FROM assistant_sessions WHERE scope_id = ?1)",
            [&key],
        )?;
        transaction.execute(
            "DELETE FROM assistant_messages
             WHERE session_id IN (SELECT id FROM assistant_sessions WHERE scope_id = ?1)",
            [&key],
        )?;
        transaction.execute("DELETE FROM assistant_sessions WHERE scope_id = ?1", [&key])?;
        transaction.execute("DELETE FROM projects WHERE id = ?1", [project_id])?;
        transaction.commit()?;
        Ok(true)
    }

    /// Loads the whole enrichment cache.
    pub fn load_enrich_cache(&self) -> Result<EnrichCache> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT ast_hash, description, step_titles_json, step_details_json, defaults_json, tags_json
             FROM enrich_cache",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
            ))
        })?;
        let mut entries = BTreeMap::new();
        for row in rows {
            let (ast_hash, description, step_titles, step_details, defaults, tags) = row?;
            entries.insert(
                ast_hash,
                EnrichEntry {
                    description,
                    step_titles: serde_json::from_str(&step_titles).unwrap_or_default(),
                    step_details: serde_json::from_str(&step_details).unwrap_or_default(),
                    defaults: serde_json::from_str(&defaults).unwrap_or_default(),
                    tags: serde_json::from_str(&tags).unwrap_or_default(),
                },
            );
        }
        Ok(EnrichCache {
            version: 1,
            entries,
        })
    }

    /// Upserts every supplied enrichment entry in one transaction.
    pub fn save_enrich_cache(&self, cache: &EnrichCache) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        for (ast_hash, entry) in &cache.entries {
            transaction.execute(
                "INSERT INTO enrich_cache
                 (ast_hash, description, step_titles_json, step_details_json, defaults_json,
                  tags_json, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(ast_hash) DO UPDATE SET
                    description = excluded.description,
                    step_titles_json = excluded.step_titles_json,
                    step_details_json = excluded.step_details_json,
                    defaults_json = excluded.defaults_json,
                    tags_json = excluded.tags_json,
                    updated_at = excluded.updated_at",
                params![
                    ast_hash,
                    entry.description,
                    serde_json::to_string(&entry.step_titles)?,
                    serde_json::to_string(&entry.step_details)?,
                    serde_json::to_string(&entry.defaults)?,
                    serde_json::to_string(&entry.tags)?,
                    now,
                ],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Resolves a canonical project root to its numeric store key inside a transaction.
    fn project_id_in(connection: &Connection, root: &Path) -> Result<i64> {
        let key = canonical_root(root)?;
        let id: Option<i64> = connection
            .query_row("SELECT id FROM projects WHERE root = ?1", [&key], |row| {
                row.get(0)
            })
            .optional()?;
        id.ok_or_else(|| anyhow!("unknown project: {key}"))
    }

    /// Reads one goal row with its normalized constraint list.
    fn load_goal(
        connection: &Connection,
        project_id: i64,
        goal_id: &str,
    ) -> Result<Option<GoalRecord>> {
        let row: Option<(String, String, String, String, i64, String, String)> = connection
            .query_row(
                "SELECT id, title, intent, constraints_json, revision, created_at, updated_at
                 FROM goals WHERE project_id = ?1 AND id = ?2",
                params![project_id, goal_id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                    ))
                },
            )
            .optional()?;
        Ok(row.map(
            |(id, title, intent, constraints, revision, created_at, updated_at)| GoalRecord {
                id,
                title,
                intent,
                constraints: parse_string_list(&constraints),
                revision,
                created_at,
                updated_at,
            },
        ))
    }

    /// Reads the active goal/skill row or the builtin defaults.
    fn load_goal_state(connection: &Connection, project_id: i64) -> Result<GoalState> {
        let row: Option<(Option<String>, String)> = connection
            .query_row(
                "SELECT active_goal_id, active_skill_id FROM project_goal_state WHERE project_id = ?1",
                [project_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        Ok(match row {
            Some((active_goal_id, active_skill_id)) => GoalState {
                active_goal_id,
                active_skill_id,
            },
            None => GoalState::default(),
        })
    }

    /// Upserts the project's active goal/skill pointers.
    fn write_goal_state(
        connection: &Connection,
        project_id: i64,
        state: &GoalState,
        now: &str,
    ) -> Result<()> {
        connection.execute(
            "INSERT INTO project_goal_state
             (project_id, active_goal_id, active_skill_id, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(project_id) DO UPDATE SET
                active_goal_id = excluded.active_goal_id,
                active_skill_id = excluded.active_skill_id,
                updated_at = excluded.updated_at",
            params![project_id, state.active_goal_id, state.active_skill_id, now],
        )?;
        Ok(())
    }

    /// Loads one plan and its ordered patches.
    fn load_plan(
        connection: &Connection,
        project_id: i64,
        plan_id: &str,
    ) -> Result<Option<PlanRecord>> {
        let row: Option<(String, String, String, String, i64, String, String, String)> = connection
            .query_row(
                "SELECT id, goal_id, skill_id, title, goal_revision, summary, created_at,
                            updated_at
                     FROM plans WHERE project_id = ?1 AND id = ?2",
                params![project_id, plan_id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                        row.get(7)?,
                    ))
                },
            )
            .optional()?;
        let Some((id, goal_id, skill_id, title, goal_revision, summary, created_at, updated_at)) =
            row
        else {
            return Ok(None);
        };
        let mut statement = connection.prepare(
            "SELECT id, title, summary, status, schema_ids_json, draft_ids_json, depends_on_json
             FROM plan_patches WHERE project_id = ?1 AND plan_id = ?2 ORDER BY position ASC",
        )?;
        let rows = statement.query_map(params![project_id, plan_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
            ))
        })?;
        let mut patches = Vec::new();
        for row in rows {
            let (id, title, summary, status, schema_ids, draft_ids, depends_on) = row?;
            patches.push(PlanPatch {
                id,
                title,
                summary,
                status,
                schema_ids: parse_string_list(&schema_ids),
                draft_ids: parse_string_list(&draft_ids),
                depends_on: parse_string_list(&depends_on),
            });
        }
        Ok(Some(PlanRecord {
            id,
            goal_id,
            goal_revision,
            skill_id,
            title,
            summary,
            patches,
            created_at,
            updated_at,
        }))
    }

    /// Lists every goal in creation order.
    pub fn list_goals(&self, root: &Path) -> Result<Vec<GoalRecord>> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let mut statement = connection.prepare(
            "SELECT id, title, intent, constraints_json, revision, created_at, updated_at
             FROM goals WHERE project_id = ?1 ORDER BY created_at ASC, id ASC",
        )?;
        let rows = statement.query_map([project_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
            ))
        })?;
        let mut goals = Vec::new();
        for row in rows {
            let (id, title, intent, constraints, revision, created_at, updated_at) = row?;
            goals.push(GoalRecord {
                id,
                title,
                intent,
                constraints: parse_string_list(&constraints),
                revision,
                created_at,
                updated_at,
            });
        }
        drop(statement);
        drop(connection);
        self.sync_goal_file(root)?;
        Ok(goals)
    }

    /// Reads one goal by id.
    pub fn get_goal(&self, root: &Path, goal_id: &str) -> Result<Option<GoalRecord>> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        Self::load_goal(&connection, project_id, goal_id)
    }

    /// Imports a user-owned goal, records revision 1 and activates it when none is active.
    pub fn create_goal(
        &self,
        root: &Path,
        title: &str,
        intent: &str,
        constraints: Vec<String>,
        note: &str,
    ) -> Result<GoalRecord> {
        let title = title.trim();
        let intent = intent.trim();
        if title.is_empty() || intent.is_empty() {
            bail!("goal title and intent are required");
        }
        let constraints = normalize_string_list(constraints);
        let constraints_json = serde_json::to_string(&constraints)?;
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, root)?;
        let now = Utc::now().to_rfc3339();
        let id = new_assistant_id("goal");
        tx.execute(
            "INSERT INTO goals
             (project_id, id, title, intent, constraints_json, revision, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6, ?6)",
            params![project_id, id, title, intent, constraints_json, now],
        )?;
        tx.execute(
            "INSERT INTO goal_revisions
             (project_id, id, goal_id, revision, title, intent, constraints_json, status, author,
              note, created_at)
             VALUES (?1, ?2, ?3, 1, ?4, ?5, ?6, 'approved', 'user', ?7, ?8)",
            params![
                project_id,
                new_assistant_id("rev"),
                id,
                title,
                intent,
                constraints_json,
                note.trim(),
                now,
            ],
        )?;
        let mut state = Self::load_goal_state(&tx, project_id)?;
        if state.active_goal_id.is_none() {
            state.active_goal_id = Some(id.clone());
        }
        Self::write_goal_state(&tx, project_id, &state, &now)?;
        tx.commit()?;
        drop(connection);
        self.sync_goal_file(root)?;
        Ok(GoalRecord {
            id,
            title: title.to_owned(),
            intent: intent.to_owned(),
            constraints,
            revision: 1,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    /// Applies a user edit as a new approved revision.
    pub fn update_goal(
        &self,
        root: &Path,
        goal_id: &str,
        title: &str,
        intent: &str,
        constraints: Vec<String>,
        author: &str,
        note: &str,
    ) -> Result<Option<GoalRecord>> {
        let title = title.trim();
        let intent = intent.trim();
        if title.is_empty() || intent.is_empty() {
            bail!("goal title and intent are required");
        }
        let constraints = normalize_string_list(constraints);
        let constraints_json = serde_json::to_string(&constraints)?;
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, root)?;
        let Some(existing) = Self::load_goal(&tx, project_id, goal_id)? else {
            return Ok(None);
        };
        let now = Utc::now().to_rfc3339();
        let next_revision: i64 = tx.query_row(
            "SELECT COALESCE(MAX(revision), 0) + 1 FROM goal_revisions
             WHERE project_id = ?1 AND goal_id = ?2",
            params![project_id, goal_id],
            |row| row.get(0),
        )?;
        tx.execute(
            "UPDATE goals SET title = ?1, intent = ?2, constraints_json = ?3, revision = ?4,
                              updated_at = ?5
             WHERE project_id = ?6 AND id = ?7",
            params![
                title,
                intent,
                constraints_json,
                next_revision,
                now,
                project_id,
                goal_id
            ],
        )?;
        tx.execute(
            "INSERT INTO goal_revisions
             (project_id, id, goal_id, revision, title, intent, constraints_json, status, author,
              note, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'approved', ?8, ?9, ?10)",
            params![
                project_id,
                new_assistant_id("rev"),
                goal_id,
                next_revision,
                title,
                intent,
                constraints_json,
                author.trim(),
                note.trim(),
                now,
            ],
        )?;
        tx.commit()?;
        drop(connection);
        self.sync_goal_file(root)?;
        Ok(Some(GoalRecord {
            id: existing.id,
            title: title.to_owned(),
            intent: intent.to_owned(),
            constraints,
            revision: next_revision,
            created_at: existing.created_at,
            updated_at: now,
        }))
    }

    /// Appends an agent-proposed edit; the live goal stays unchanged until approved.
    pub fn propose_goal_edit(
        &self,
        root: &Path,
        goal_id: &str,
        title: Option<&str>,
        intent: Option<&str>,
        constraints: Option<Vec<String>>,
        note: &str,
    ) -> Result<Option<GoalRevision>> {
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, root)?;
        let Some(existing) = Self::load_goal(&tx, project_id, goal_id)? else {
            return Ok(None);
        };
        let title = title.unwrap_or(&existing.title).trim().to_owned();
        let intent = intent.unwrap_or(&existing.intent).trim().to_owned();
        if title.is_empty() || intent.is_empty() {
            bail!("goal title and intent are required");
        }
        let constraints = constraints
            .map(normalize_string_list)
            .unwrap_or_else(|| existing.constraints.clone());
        let constraints_json = serde_json::to_string(&constraints)?;
        let now = Utc::now().to_rfc3339();
        let revision: i64 = tx.query_row(
            "SELECT COALESCE(MAX(revision), 0) + 1 FROM goal_revisions
             WHERE project_id = ?1 AND goal_id = ?2",
            params![project_id, goal_id],
            |row| row.get(0),
        )?;
        let id = new_assistant_id("rev");
        tx.execute(
            "INSERT INTO goal_revisions
             (project_id, id, goal_id, revision, title, intent, constraints_json, status, author,
              note, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'proposed', 'agent', ?8, ?9)",
            params![
                project_id,
                id,
                goal_id,
                revision,
                title,
                intent,
                constraints_json,
                note.trim(),
                now,
            ],
        )?;
        tx.commit()?;
        Ok(Some(GoalRevision {
            id,
            goal_id: goal_id.to_owned(),
            revision,
            title,
            intent,
            constraints,
            status: "proposed".to_owned(),
            author: "agent".to_owned(),
            note: note.trim().to_owned(),
            created_at: now,
        }))
    }

    /// Approves a proposed revision and makes it the current goal.
    pub fn approve_goal_edit(
        &self,
        root: &Path,
        goal_id: &str,
        revision: i64,
    ) -> Result<Option<GoalRecord>> {
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, root)?;
        let Some(existing) = Self::load_goal(&tx, project_id, goal_id)? else {
            return Ok(None);
        };
        let proposal: Option<(String, String, String, String)> = tx
            .query_row(
                "SELECT title, intent, constraints_json, status FROM goal_revisions
                 WHERE project_id = ?1 AND goal_id = ?2 AND revision = ?3 AND status = 'proposed'",
                params![project_id, goal_id, revision],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        let Some((title, intent, constraints_json, _)) = proposal else {
            return Ok(None);
        };
        let constraints = parse_string_list(&constraints_json);
        let now = Utc::now().to_rfc3339();
        tx.execute(
            "UPDATE goal_revisions SET status = 'approved'
             WHERE project_id = ?1 AND goal_id = ?2 AND revision = ?3",
            params![project_id, goal_id, revision],
        )?;
        tx.execute(
            "UPDATE goals SET title = ?1, intent = ?2, constraints_json = ?3, revision = ?4,
                              updated_at = ?5
             WHERE project_id = ?6 AND id = ?7",
            params![
                title,
                intent,
                constraints_json,
                revision,
                now,
                project_id,
                goal_id
            ],
        )?;
        tx.commit()?;
        drop(connection);
        self.sync_goal_file(root)?;
        Ok(Some(GoalRecord {
            id: existing.id,
            title,
            intent,
            constraints,
            revision,
            created_at: existing.created_at,
            updated_at: now,
        }))
    }

    /// Rejects a proposed revision; the goal stays unchanged.
    pub fn reject_goal_edit(
        &self,
        root: &Path,
        goal_id: &str,
        revision: i64,
    ) -> Result<Option<GoalRevision>> {
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, root)?;
        let row: Option<(String, i64, String, String, String, String, String, String)> = tx
            .query_row(
                "SELECT id, revision, title, intent, constraints_json, status, author, created_at
                 FROM goal_revisions
                 WHERE project_id = ?1 AND goal_id = ?2 AND revision = ?3 AND status = 'proposed'",
                params![project_id, goal_id, revision],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                        row.get(7)?,
                    ))
                },
            )
            .optional()?;
        let Some((id, rev, title, intent, constraints_json, _, author, created_at)) = row else {
            return Ok(None);
        };
        let note: String = tx.query_row(
            "SELECT note FROM goal_revisions
             WHERE project_id = ?1 AND goal_id = ?2 AND revision = ?3",
            params![project_id, goal_id, revision],
            |row| row.get(0),
        )?;
        tx.execute(
            "UPDATE goal_revisions SET status = 'rejected'
             WHERE project_id = ?1 AND goal_id = ?2 AND revision = ?3",
            params![project_id, goal_id, revision],
        )?;
        tx.commit()?;
        Ok(Some(GoalRevision {
            id,
            goal_id: goal_id.to_owned(),
            revision: rev,
            title,
            intent,
            constraints: parse_string_list(&constraints_json),
            status: "rejected".to_owned(),
            author,
            note,
            created_at,
        }))
    }

    /// Returns every revision of one goal in ascending revision order.
    pub fn goal_revisions(&self, root: &Path, goal_id: &str) -> Result<Vec<GoalRevision>> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let mut statement = connection.prepare(
            "SELECT id, goal_id, revision, title, intent, constraints_json, status, author,
                    note, created_at
             FROM goal_revisions WHERE project_id = ?1 AND goal_id = ?2
             ORDER BY revision ASC",
        )?;
        let rows = statement.query_map(params![project_id, goal_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, String>(9)?,
            ))
        })?;
        let mut revisions = Vec::new();
        for row in rows {
            let (
                id,
                goal_id,
                revision,
                title,
                intent,
                constraints,
                status,
                author,
                note,
                created_at,
            ) = row?;
            revisions.push(GoalRevision {
                id,
                goal_id,
                revision,
                title,
                intent,
                constraints: parse_string_list(&constraints),
                status,
                author,
                note,
                created_at,
            });
        }
        Ok(revisions)
    }

    /// Deletes one goal with its revisions, plans and patches.
    pub fn delete_goal(&self, root: &Path, goal_id: &str) -> Result<bool> {
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, root)?;
        let exists: Option<i64> = tx
            .query_row(
                "SELECT 1 FROM goals WHERE project_id = ?1 AND id = ?2",
                params![project_id, goal_id],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Ok(false);
        }
        tx.execute(
            "DELETE FROM plan_patches WHERE project_id = ?1
             AND plan_id IN (SELECT id FROM plans WHERE project_id = ?1 AND goal_id = ?2)",
            params![project_id, goal_id],
        )?;
        tx.execute(
            "DELETE FROM plans WHERE project_id = ?1 AND goal_id = ?2",
            params![project_id, goal_id],
        )?;
        tx.execute(
            "DELETE FROM goal_revisions WHERE project_id = ?1 AND goal_id = ?2",
            params![project_id, goal_id],
        )?;
        tx.execute(
            "DELETE FROM goals WHERE project_id = ?1 AND id = ?2",
            params![project_id, goal_id],
        )?;
        let state = Self::load_goal_state(&tx, project_id)?;
        if state.active_goal_id.as_deref() == Some(goal_id) {
            let next: Option<String> = tx
                .query_row(
                    "SELECT id FROM goals WHERE project_id = ?1 ORDER BY created_at DESC, id DESC LIMIT 1",
                    [project_id],
                    |row| row.get(0),
                )
                .optional()?;
            let next_state = GoalState {
                active_goal_id: next,
                active_skill_id: state.active_skill_id,
            };
            let now = Utc::now().to_rfc3339();
            Self::write_goal_state(&tx, project_id, &next_state, &now)?;
        }
        tx.commit()?;
        drop(connection);
        self.sync_goal_file(root)?;
        Ok(true)
    }

    /// Lists the builtin skills followed by project custom skills.
    pub fn list_skills(&self, root: &Path) -> Result<Vec<SkillRecord>> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let mut skills = builtin_skills();
        let mut statement = connection.prepare(
            "SELECT id, name, description, instructions, created_at, updated_at
             FROM skills WHERE project_id = ?1 ORDER BY created_at ASC, id ASC",
        )?;
        let rows = statement.query_map([project_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
            ))
        })?;
        for row in rows {
            let (id, name, description, instructions, created_at, updated_at) = row?;
            skills.push(SkillRecord {
                id,
                name,
                description,
                instructions,
                builtin: false,
                created_at,
                updated_at,
            });
        }
        sync_skill_files(Path::new(&canonical_root(root)?), &skills)?;
        Ok(skills)
    }

    /// Reads one skill by id, including every code-owned builtin.
    pub fn get_skill(&self, root: &Path, skill_id: &str) -> Result<Option<SkillRecord>> {
        let project_root = PathBuf::from(canonical_root(root)?);
        if let Some(skill) = builtin_skill(skill_id) {
            write_skill_file(&project_root, &skill)?;
            return Ok(Some(skill));
        }
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let row: Option<(String, String, String, String, String, String)> = connection
            .query_row(
                "SELECT id, name, description, instructions, created_at, updated_at
                 FROM skills WHERE project_id = ?1 AND id = ?2",
                params![project_id, skill_id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                },
            )
            .optional()?;
        let skill = row.map(
            |(id, name, description, instructions, created_at, updated_at)| SkillRecord {
                id,
                name,
                description,
                instructions,
                builtin: false,
                created_at,
                updated_at,
            },
        );
        if let Some(skill) = &skill {
            write_skill_file(&project_root, skill)?;
        }
        Ok(skill)
    }

    /// Imports a custom planning skill for one project.
    pub fn create_skill(
        &self,
        root: &Path,
        name: &str,
        description: &str,
        instructions: &str,
    ) -> Result<SkillRecord> {
        let name = name.trim();
        let instructions = instructions.trim();
        if name.is_empty() || instructions.is_empty() {
            bail!("skill name and instructions are required");
        }
        let id = new_assistant_id("skill");
        let now = Utc::now().to_rfc3339();
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let candidate = SkillRecord {
            id: id.clone(),
            name: name.to_owned(),
            builtin: false,
            ..SkillRecord::default()
        };
        let slug = skill_folder_slug(&candidate);
        if slug == DEFAULT_SKILL_ID || slug.starts_with("fnscope-") {
            bail!("skill name conflicts with a built-in skill folder `{slug}`");
        }
        let existing = {
            let mut statement =
                connection.prepare("SELECT id, name FROM skills WHERE project_id = ?1")?;
            let rows = statement.query_map([project_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (existing_id, existing_name) in existing {
            if existing_name.eq_ignore_ascii_case(name) {
                bail!("a skill named `{name}` already exists");
            }
            let existing_skill = SkillRecord {
                id: existing_id,
                name: existing_name,
                builtin: false,
                ..SkillRecord::default()
            };
            if skill_folder_slug(&existing_skill) == slug {
                bail!("a skill with the same folder name `{slug}` already exists");
            }
        }
        connection.execute(
            "INSERT INTO skills
             (project_id, id, name, description, instructions, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            params![project_id, id, name, description.trim(), instructions, now],
        )?;
        let skill = SkillRecord {
            id,
            name: name.to_owned(),
            description: description.trim().to_owned(),
            instructions: instructions.to_owned(),
            builtin: false,
            created_at: now.clone(),
            updated_at: now,
        };
        write_skill_file(Path::new(&canonical_root(root)?), &skill)?;
        Ok(skill)
    }

    /// Updates a custom skill; the builtin skill is immutable.
    pub fn update_skill(
        &self,
        root: &Path,
        skill_id: &str,
        name: &str,
        description: &str,
        instructions: &str,
    ) -> Result<Option<SkillRecord>> {
        if skill_id == DEFAULT_SKILL_ID {
            bail!("the builtin skill cannot be edited");
        }
        if is_builtin_skill_id(skill_id) {
            bail!("skill `{skill_id}` is built-in and read-only; it cannot be edited");
        }
        let name = name.trim();
        let instructions = instructions.trim();
        if name.is_empty() || instructions.is_empty() {
            bail!("skill name and instructions are required");
        }
        let now = Utc::now().to_rfc3339();
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let candidate = SkillRecord {
            id: skill_id.to_owned(),
            name: name.to_owned(),
            builtin: false,
            ..SkillRecord::default()
        };
        let slug = skill_folder_slug(&candidate);
        if slug == DEFAULT_SKILL_ID || slug.starts_with("fnscope-") {
            bail!("skill name conflicts with a built-in skill folder `{slug}`");
        }
        let existing = {
            let mut statement = connection
                .prepare("SELECT id, name FROM skills WHERE project_id = ?1 AND id <> ?2")?;
            let rows = statement.query_map(params![project_id, skill_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (existing_id, existing_name) in existing {
            if existing_name.eq_ignore_ascii_case(name) {
                bail!("a skill named `{name}` already exists");
            }
            let existing_skill = SkillRecord {
                id: existing_id,
                name: existing_name,
                builtin: false,
                ..SkillRecord::default()
            };
            if skill_folder_slug(&existing_skill) == slug {
                bail!("a skill with the same folder name `{slug}` already exists");
            }
        }
        let previous_name: Option<String> = connection
            .query_row(
                "SELECT name FROM skills WHERE project_id = ?1 AND id = ?2",
                params![project_id, skill_id],
                |row| row.get(0),
            )
            .optional()?;
        let changed = connection.execute(
            "UPDATE skills SET name = ?1, description = ?2, instructions = ?3, updated_at = ?4
             WHERE project_id = ?5 AND id = ?6",
            params![
                name,
                description.trim(),
                instructions,
                now,
                project_id,
                skill_id
            ],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        let created_at: String = connection.query_row(
            "SELECT created_at FROM skills WHERE project_id = ?1 AND id = ?2",
            params![project_id, skill_id],
            |row| row.get(0),
        )?;
        let skill = SkillRecord {
            id: skill_id.to_owned(),
            name: name.to_owned(),
            description: description.trim().to_owned(),
            instructions: instructions.to_owned(),
            builtin: false,
            created_at,
            updated_at: now,
        };
        let canonical = canonical_root(root)?;
        let root_path = Path::new(&canonical);
        write_skill_file(root_path, &skill)?;
        if let Some(previous_name) = previous_name {
            let previous = SkillRecord {
                id: skill_id.to_owned(),
                name: previous_name,
                builtin: false,
                ..SkillRecord::default()
            };
            let previous_slug = skill_folder_slug(&previous);
            if previous_slug != slug {
                remove_skill_folder(root_path, &previous_slug);
            }
        }
        let legacy_slug = skill_slug(skill_id);
        if legacy_slug != slug {
            remove_skill_folder(root_path, &legacy_slug);
        }
        Ok(Some(skill))
    }

    /// Deletes a custom skill; the builtin skill can never be deleted.
    pub fn delete_skill(&self, root: &Path, skill_id: &str) -> Result<bool> {
        if skill_id == DEFAULT_SKILL_ID {
            bail!("the builtin skill cannot be deleted");
        }
        if is_builtin_skill_id(skill_id) {
            bail!("skill `{skill_id}` is built-in and read-only; it cannot be deleted");
        }
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, root)?;
        let deleted_name: Option<String> = tx
            .query_row(
                "SELECT name FROM skills WHERE project_id = ?1 AND id = ?2",
                params![project_id, skill_id],
                |row| row.get(0),
            )
            .optional()?;
        let deleted = tx.execute(
            "DELETE FROM skills WHERE project_id = ?1 AND id = ?2",
            params![project_id, skill_id],
        )?;
        if deleted > 0 {
            let mut state = Self::load_goal_state(&tx, project_id)?;
            if state.active_skill_id == skill_id {
                state.active_skill_id = DEFAULT_SKILL_ID.to_owned();
                let now = Utc::now().to_rfc3339();
                Self::write_goal_state(&tx, project_id, &state, &now)?;
            }
        }
        tx.commit()?;
        if deleted > 0 {
            let canonical = canonical_root(root)?;
            let root_path = Path::new(&canonical);
            if let Some(name) = deleted_name {
                let skill = SkillRecord {
                    id: skill_id.to_owned(),
                    name,
                    builtin: false,
                    ..SkillRecord::default()
                };
                remove_skill_folder(root_path, &skill_folder_slug(&skill));
            }
            remove_skill_folder(root_path, &skill_slug(skill_id));
        }
        Ok(deleted > 0)
    }

    /// Creates a project type/model definition; names are unique case-insensitively.
    pub fn create_type(&self, root: &Path, input: &TypeDefinition) -> Result<TypeDefinition> {
        let name = input.name.trim();
        if name.is_empty() {
            bail!("type name is required");
        }
        let id = if input.id.trim().is_empty() {
            new_assistant_id("type")
        } else {
            let id = input.id.trim().to_owned();
            if id.len() > 128
                || !id.bytes().all(|byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'-')
                })
            {
                bail!("invalid type id: {id}");
            }
            id
        };
        let kind = if input.kind.trim().is_empty() {
            "model".to_owned()
        } else {
            input.kind.trim().to_ascii_lowercase()
        };
        let description = input
            .description
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned);
        let fields: Vec<SchemaField> = input
            .fields
            .iter()
            .enumerate()
            .map(|(index, field)| {
                let field_name = field.name.trim().to_owned();
                if field_name.is_empty() {
                    return Err(anyhow!("type field name is required"));
                }
                let field_id = if field.id.trim().is_empty() {
                    format!("field-{}", index + 1)
                } else {
                    field.id.trim().to_owned()
                };
                Ok(SchemaField {
                    id: field_id,
                    name: field_name,
                    field_type: field.field_type.trim().to_owned(),
                    required: field.required,
                    constraints: field.constraints.clone(),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let source_file = input
            .source_file
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned);
        let now = Utc::now().to_rfc3339();
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let existing = {
            let mut statement = connection
                .prepare("SELECT id, name FROM type_definitions WHERE project_id = ?1")?;
            let rows = statement.query_map([project_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let key = fnscope_model::type_name_key(name);
        for (existing_id, existing_name) in existing {
            if existing_id == id {
                bail!("type id already exists: {id}");
            }
            if fnscope_model::type_name_key(&existing_name) == key {
                bail!("a type or model named `{name}` already exists");
            }
        }
        let fields_json = serde_json::to_string(&fields)?;
        connection.execute(
            "INSERT INTO type_definitions
             (project_id, id, name, kind, description, fields_json, definition, source_file, origin, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
            params![
                project_id,
                id,
                name,
                kind,
                description.clone().unwrap_or_default(),
                fields_json,
                input.definition.trim(),
                source_file.clone(),
                if input.origin.trim().is_empty() {
                    "authored"
                } else {
                    input.origin.trim()
                },
                now,
            ],
        )?;
        Ok(TypeDefinition {
            id,
            name: name.to_owned(),
            kind,
            description,
            fields,
            definition: input.definition.trim().to_owned(),
            source_file,
            origin: if input.origin.trim().is_empty() {
                "authored".to_owned()
            } else {
                input.origin.trim().to_owned()
            },
            created_at: now.clone(),
            updated_at: now,
        })
    }

    /// Lists project type/model definitions in creation order.
    pub fn list_types(&self, root: &Path) -> Result<Vec<TypeDefinition>> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let mut statement = connection.prepare(
            "SELECT id, name, kind, description, fields_json, definition, source_file, origin, created_at, updated_at
             FROM type_definitions WHERE project_id = ?1 ORDER BY created_at ASC, id ASC",
        )?;
        let rows = statement.query_map([project_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, String>(9)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (
                id,
                name,
                kind,
                description,
                fields_json,
                definition,
                source_file,
                origin,
                created_at,
                updated_at,
            ) = row?;
            out.push(TypeDefinition {
                id,
                name,
                kind,
                description: Some(description).filter(|text| !text.is_empty()),
                fields: serde_json::from_str(&fields_json).unwrap_or_default(),
                definition,
                source_file,
                origin,
                created_at,
                updated_at,
            });
        }
        Ok(out)
    }

    /// Reads one type/model definition by id.
    pub fn get_type(&self, root: &Path, id: &str) -> Result<Option<TypeDefinition>> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let row = connection
            .query_row(
                "SELECT id, name, kind, description, fields_json, definition, source_file, origin, created_at, updated_at
                 FROM type_definitions WHERE project_id = ?1 AND id = ?2",
                params![project_id, id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, Option<String>>(6)?,
                        row.get::<_, String>(7)?,
                        row.get::<_, String>(8)?,
                        row.get::<_, String>(9)?,
                    ))
                },
            )
            .optional()?;
        Ok(row.map(
            |(
                id,
                name,
                kind,
                description,
                fields_json,
                definition,
                source_file,
                origin,
                created_at,
                updated_at,
            )| TypeDefinition {
                id,
                name,
                kind,
                description: Some(description).filter(|text| !text.is_empty()),
                fields: serde_json::from_str(&fields_json).unwrap_or_default(),
                definition,
                source_file,
                origin,
                created_at,
                updated_at,
            },
        ))
    }

    /// Updates one type/model definition while keeping its creation timestamp.
    pub fn update_type(
        &self,
        root: &Path,
        id: &str,
        input: &TypeDefinition,
    ) -> Result<Option<TypeDefinition>> {
        let existing = self.get_type(root, id)?;
        let Some(existing) = existing else {
            return Ok(None);
        };
        let name = input.name.trim();
        if name.is_empty() {
            bail!("type name is required");
        }
        let key = fnscope_model::type_name_key(name);
        let kind = if input.kind.trim().is_empty() {
            existing.kind.clone()
        } else {
            input.kind.trim().to_ascii_lowercase()
        };
        let description = input
            .description
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned);
        let fields: Vec<SchemaField> = input
            .fields
            .iter()
            .enumerate()
            .map(|(index, field)| {
                let field_name = field.name.trim().to_owned();
                if field_name.is_empty() {
                    return Err(anyhow!("type field name is required"));
                }
                let field_id = if field.id.trim().is_empty() {
                    format!("field-{}", index + 1)
                } else {
                    field.id.trim().to_owned()
                };
                Ok(SchemaField {
                    id: field_id,
                    name: field_name,
                    field_type: field.field_type.trim().to_owned(),
                    required: field.required,
                    constraints: field.constraints.clone(),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let now = Utc::now().to_rfc3339();
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let others = {
            let mut statement = connection.prepare(
                "SELECT id, name FROM type_definitions WHERE project_id = ?1 AND id <> ?2",
            )?;
            let rows = statement.query_map(params![project_id, id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (other_id, other_name) in others {
            if fnscope_model::type_name_key(&other_name) == key {
                bail!("a type or model named `{name}` already exists");
            }
            let _ = other_id;
        }
        connection.execute(
            "UPDATE type_definitions SET name = ?1, kind = ?2, description = ?3, fields_json = ?4,
                definition = ?5, source_file = ?6, updated_at = ?7
             WHERE project_id = ?8 AND id = ?9",
            params![
                name,
                kind,
                description.clone().unwrap_or_default(),
                serde_json::to_string(&fields)?,
                input.definition.trim(),
                input
                    .source_file
                    .as_deref()
                    .map(str::trim)
                    .filter(|text| !text.is_empty()),
                now,
                project_id,
                id,
            ],
        )?;
        Ok(Some(TypeDefinition {
            id: id.to_owned(),
            name: name.to_owned(),
            kind,
            description,
            fields,
            definition: input.definition.trim().to_owned(),
            source_file: input
                .source_file
                .as_deref()
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_owned),
            origin: existing.origin,
            created_at: existing.created_at,
            updated_at: now,
        }))
    }

    /// Deletes one type/model definition; returns false when it did not exist.
    pub fn delete_type(&self, root: &Path, id: &str) -> Result<bool> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let deleted = connection.execute(
            "DELETE FROM type_definitions WHERE project_id = ?1 AND id = ?2",
            params![project_id, id],
        )?;
        Ok(deleted > 0)
    }

    /// Creates a user-owned annotation; agents use `create_annotation_note`.
    pub fn create_annotation(&self, root: &Path, input: &Annotation) -> Result<Annotation> {
        self.create_annotation_with_author(root, input, "user")
    }

    /// Creates an open assistant-authored annotation note for follow-up work.
    pub fn create_annotation_note(&self, root: &Path, input: &Annotation) -> Result<Annotation> {
        self.create_annotation_with_author(root, input, "agent")
    }

    /// Shared creator; `author` is fixed by the calling route or tool, never input.
    fn create_annotation_with_author(
        &self,
        root: &Path,
        input: &Annotation,
        author: &str,
    ) -> Result<Annotation> {
        let target_kind = input.target_kind.trim().to_ascii_lowercase();
        if !matches!(
            target_kind.as_str(),
            "schema" | "draft" | "function" | "type" | "project"
        ) {
            bail!("annotation target kind must be schema, draft, function, type or project");
        }
        let target_id = input.target_id.trim();
        if target_id.is_empty() {
            bail!("annotation target id is required");
        }
        let title = input.title.trim();
        let body = input.body.trim();
        if title.is_empty() || body.is_empty() {
            bail!("annotation title and body are required");
        }
        let anchor = normalize_annotation_anchor(input.anchor.as_ref())?;
        let anchor_json = anchor.as_ref().map(serde_json::to_string).transpose()?;
        let id = new_assistant_id("annotation");
        let now = Utc::now().to_rfc3339();
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        connection.execute(
            "INSERT INTO annotations
             (project_id, id, target_kind, target_id, target_name, title, body, status, author,
              author_kind, anchor_json, change_id, resolved_by, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'open', ?8, ?8, ?9, NULL, NULL, ?10, ?10)",
            params![
                project_id,
                id,
                target_kind,
                target_id,
                input
                    .target_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|text| !text.is_empty()),
                title,
                body,
                author,
                anchor_json,
                now,
            ],
        )?;
        Ok(Annotation {
            id,
            target_kind,
            target_id: target_id.to_owned(),
            target_name: input
                .target_name
                .as_deref()
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_owned),
            title: title.to_owned(),
            body: body.to_owned(),
            status: "open".to_owned(),
            author: author.to_owned(),
            author_kind: author.to_owned(),
            anchor,
            change_id: None,
            resolved_by: None,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    /// Lists annotations, optionally filtered by `open`, `stale`, `in_progress`,
    /// `resolved`, `dismissed`, `active` (`open` + `stale` + `in_progress`) or `all`.
    pub fn list_annotations(&self, root: &Path, filter: Option<&str>) -> Result<Vec<Annotation>> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let filter = filter.map(str::trim).filter(|value| !value.is_empty());
        let (clause, exact) = match filter {
            None | Some("all") => ("", None),
            Some("active") => (" AND status IN ('open', 'stale', 'in_progress')", None),
            Some(status @ ("open" | "stale" | "in_progress" | "resolved" | "dismissed")) => {
                (" AND status = ?2", Some(status))
            }
            Some(other) => bail!("unknown annotation status filter: {other}"),
        };
        let sql = format!(
            "SELECT id, target_kind, target_id, target_name, title, body, status, author,
                    change_id, resolved_by, created_at, updated_at, author_kind, anchor_json
             FROM annotations WHERE project_id = ?1{clause}
             ORDER BY created_at DESC, id DESC"
        );
        let mut statement = connection.prepare(&sql)?;
        let rows = match exact {
            Some(status) => {
                statement.query_map(params![project_id, status], annotation_from_row)?
            }
            None => statement.query_map(params![project_id], annotation_from_row)?,
        };
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Returns one annotation by id.
    pub fn get_annotation(&self, root: &Path, id: &str) -> Result<Option<Annotation>> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let annotation = connection
            .query_row(
                "SELECT id, target_kind, target_id, target_name, title, body, status, author,
                        change_id, resolved_by, created_at, updated_at, author_kind, anchor_json
                 FROM annotations WHERE project_id = ?1 AND id = ?2",
                params![project_id, id],
                annotation_from_row,
            )
            .optional()?;
        Ok(annotation)
    }

    /// Returns replies for one annotation in creation order.
    pub fn annotation_replies(
        &self,
        root: &Path,
        annotation_id: &str,
    ) -> Result<Vec<AnnotationReply>> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let mut statement = connection.prepare(
            "SELECT id, annotation_id, author, body, status, change_id, created_at
             FROM annotation_replies WHERE project_id = ?1 AND annotation_id = ?2
             ORDER BY created_at ASC, id ASC",
        )?;
        let rows = statement.query_map(
            params![project_id, annotation_id],
            annotation_reply_from_row,
        )?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Returns one annotation together with its replies.
    pub fn annotation_detail(&self, root: &Path, id: &str) -> Result<Option<AnnotationDetail>> {
        let Some(annotation) = self.get_annotation(root, id)? else {
            return Ok(None);
        };
        let replies = self.annotation_replies(root, id)?;
        Ok(Some(AnnotationDetail {
            annotation,
            replies,
        }))
    }

    /// Counts annotations by status; `active` is `open` plus `stale`.
    pub fn annotation_counts(&self, root: &Path) -> Result<AnnotationCounts> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let mut statement = connection.prepare(
            "SELECT status, COUNT(*) FROM annotations WHERE project_id = ?1 GROUP BY status",
        )?;
        let rows = statement.query_map([project_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?;
        let mut counts = AnnotationCounts::default();
        for row in rows {
            let (status, count) = row?;
            let count = usize::try_from(count).unwrap_or(0);
            match status.as_str() {
                "open" => counts.open = count,
                "stale" => counts.stale = count,
                "in_progress" => counts.in_progress = count,
                "resolved" => counts.resolved = count,
                "dismissed" => counts.dismissed = count,
                _ => {}
            }
        }
        counts.active = counts.open + counts.stale + counts.in_progress;
        Ok(counts)
    }

    /// Updates the user-editable title and body of one annotation.
    pub fn update_annotation(
        &self,
        root: &Path,
        id: &str,
        title: &str,
        body: &str,
    ) -> Result<Option<Annotation>> {
        let title = title.trim();
        let body = body.trim();
        if title.is_empty() || body.is_empty() {
            bail!("annotation title and body are required");
        }
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let changed = connection.execute(
            "UPDATE annotations SET title = ?1, body = ?2, updated_at = ?3
             WHERE project_id = ?4 AND id = ?5",
            params![title, body, Utc::now().to_rfc3339(), project_id, id],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        drop(connection);
        self.get_annotation(root, id)
    }

    /// Sets an annotation status; `resolved_by` is `user` or `apply`, never `agent`.
    pub fn set_annotation_status(
        &self,
        root: &Path,
        id: &str,
        status: &str,
        resolved_by: Option<&str>,
    ) -> Result<Option<Annotation>> {
        let status = status.trim().to_ascii_lowercase();
        if !matches!(
            status.as_str(),
            "open" | "stale" | "in_progress" | "resolved" | "dismissed"
        ) {
            bail!("unknown annotation status: {status}");
        }
        let resolved = if status == "resolved" {
            let by = resolved_by
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or("user");
            if by != "apply" && by != "user" {
                bail!("resolved_by must be user or apply");
            }
            Some(by.to_owned())
        } else {
            None
        };
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let changed = connection.execute(
            "UPDATE annotations SET status = ?1, resolved_by = ?2, updated_at = ?3
             WHERE project_id = ?4 AND id = ?5",
            params![status, resolved, Utc::now().to_rfc3339(), project_id, id],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        drop(connection);
        self.get_annotation(root, id)
    }

    /// Agent-scoped status change: only the agent's own notes may move between
    /// `open` and `in_progress`, starting from one of those two states. Humans
    /// keep `resolved`/`dismissed` (and any other status they set) even for
    /// agent-authored notes.
    pub fn set_annotation_status_by_agent(
        &self,
        root: &Path,
        id: &str,
        status: &str,
    ) -> Result<Option<Annotation>> {
        let status = status.trim().to_ascii_lowercase();
        if !matches!(status.as_str(), "open" | "in_progress") {
            bail!("agents may only set annotation status to open or in_progress");
        }
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let existing = connection
            .query_row(
                "SELECT author, status FROM annotations WHERE project_id = ?1 AND id = ?2",
                params![project_id, id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()?;
        let Some((author, current)) = existing else {
            return Ok(None);
        };
        if author != "agent" {
            bail!("agents may only change status of annotations they authored");
        }
        if !matches!(current.as_str(), "open" | "in_progress") {
            bail!("agents may only move their own open or in_progress notes");
        }
        connection.execute(
            "UPDATE annotations SET status = ?1, resolved_by = NULL, updated_at = ?2
             WHERE project_id = ?3 AND id = ?4",
            params![status, Utc::now().to_rfc3339(), project_id, id],
        )?;
        drop(connection);
        self.get_annotation(root, id)
    }

    /// Appends a reply to an active annotation. Agents may only add `planned`
    /// proposals; `note` is reserved for user replies.
    pub fn add_annotation_reply(
        &self,
        root: &Path,
        annotation_id: &str,
        author: &str,
        body: &str,
        status: &str,
        change_id: Option<&str>,
    ) -> Result<AnnotationReply> {
        let author = author.trim().to_ascii_lowercase();
        if author != "user" && author != "agent" {
            bail!("annotation reply author must be user or agent");
        }
        let status = status.trim().to_ascii_lowercase();
        if status != "planned" && status != "note" {
            bail!("annotation reply status must be planned or note");
        }
        if author == "agent" && status != "planned" {
            bail!("agent annotation replies must be planned proposals");
        }
        let body = body.trim();
        if body.is_empty() {
            bail!("annotation reply body is required");
        }
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let existing = connection
            .query_row(
                "SELECT status FROM annotations WHERE project_id = ?1 AND id = ?2",
                params![project_id, annotation_id],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        let Some(existing_status) = existing else {
            bail!("unknown annotation: {annotation_id}");
        };
        if !matches!(existing_status.as_str(), "open" | "stale" | "in_progress") {
            bail!("annotation is not active: {annotation_id}");
        }
        let id = new_assistant_id("reply");
        let now = Utc::now().to_rfc3339();
        let change_id = change_id
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        connection.execute(
            "INSERT INTO annotation_replies
             (project_id, id, annotation_id, author, body, status, change_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                project_id,
                id,
                annotation_id,
                author,
                body,
                status,
                change_id,
                now
            ],
        )?;
        Ok(AnnotationReply {
            id,
            annotation_id: annotation_id.to_owned(),
            author,
            body: body.to_owned(),
            status,
            change_id,
            created_at: now,
        })
    }

    /// Creates a preview Change Blueprint with targeted patches only.
    pub fn create_change_blueprint(
        &self,
        root: &Path,
        input: &ChangeBlueprint,
    ) -> Result<ChangeBlueprint> {
        let title = input.title.trim();
        if title.is_empty() {
            bail!("change blueprint title is required");
        }
        if input.patches.is_empty() {
            bail!("a change blueprint preview needs at least one targeted patch");
        }
        let mut patches = Vec::with_capacity(input.patches.len());
        for (index, patch) in input.patches.iter().enumerate() {
            let file_path = patch.file_path.trim();
            if file_path.is_empty() {
                bail!("patch {} file path is required", index + 1);
            }
            if patch.old_text.is_empty() {
                bail!("patch {} needs a non-empty oldText hunk", index + 1);
            }
            if patch.base_hash.trim().is_empty() {
                bail!("patch {} needs a base hash", index + 1);
            }
            if patch.start_line.is_some() != patch.end_line.is_some()
                || matches!((patch.start_line, patch.end_line), (Some(start), Some(end)) if end < start || start == 0)
            {
                bail!("patch {} has an invalid line span", index + 1);
            }
            let id = if patch.id.trim().is_empty() {
                format!("patch-{}", index + 1)
            } else {
                patch.id.trim().to_owned()
            };
            patches.push(ChangePatch {
                id,
                file_path: file_path.to_owned(),
                base_hash: patch.base_hash.trim().to_owned(),
                start_line: patch.start_line,
                end_line: patch.end_line,
                old_text: patch.old_text.clone(),
                replacement: patch.replacement.clone(),
                status: "preview".to_owned(),
                applied_at: None,
            });
        }
        let annotation_ids: Vec<String> = input
            .annotation_ids
            .iter()
            .map(|id| id.trim().to_owned())
            .filter(|id| !id.is_empty())
            .collect();
        let id = new_assistant_id("change");
        let now = Utc::now().to_rfc3339();
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let project_id = Self::project_id_in(&transaction, root)?;
        transaction.execute(
            "INSERT INTO change_blueprints
             (project_id, id, title, summary, annotation_ids_json, status, created_by,
              applied_at, promoted_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'preview', 'user', NULL, NULL, ?6, ?6)",
            params![
                project_id,
                id,
                title,
                input.summary.trim(),
                serde_json::to_string(&annotation_ids)?,
                now,
            ],
        )?;
        for (position, patch) in patches.iter().enumerate() {
            transaction.execute(
                "INSERT INTO change_blueprint_patches
                 (project_id, blueprint_id, position, id, proposed_json, status, applied_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'preview', NULL)",
                params![
                    project_id,
                    id,
                    position as i64,
                    patch.id,
                    serde_json::to_string(patch)?,
                ],
            )?;
        }
        transaction.commit()?;
        Ok(ChangeBlueprint {
            id,
            title: title.to_owned(),
            summary: input.summary.trim().to_owned(),
            annotation_ids,
            status: "preview".to_owned(),
            patches,
            created_by: "user".to_owned(),
            applied_at: None,
            promoted_at: None,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    fn load_change_blueprint(
        connection: &Connection,
        project_id: i64,
        id: &str,
    ) -> Result<Option<ChangeBlueprint>> {
        let row = connection
            .query_row(
                "SELECT id, title, summary, annotation_ids_json, status, created_by,
                        applied_at, promoted_at, created_at, updated_at
                 FROM change_blueprints WHERE project_id = ?1 AND id = ?2",
                params![project_id, id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, Option<String>>(6)?,
                        row.get::<_, Option<String>>(7)?,
                        row.get::<_, String>(8)?,
                        row.get::<_, String>(9)?,
                    ))
                },
            )
            .optional()?;
        let Some((
            id,
            title,
            summary,
            annotation_ids_json,
            status,
            created_by,
            applied_at,
            promoted_at,
            created_at,
            updated_at,
        )) = row
        else {
            return Ok(None);
        };
        let mut statement = connection.prepare(
            "SELECT id, proposed_json, status, applied_at FROM change_blueprint_patches
             WHERE project_id = ?1 AND blueprint_id = ?2 ORDER BY position ASC",
        )?;
        let patch_rows = statement.query_map(params![project_id, id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })?;
        let mut patches = Vec::new();
        for row in patch_rows {
            let (patch_id, proposed_json, patch_status, patch_applied_at) = row?;
            let mut patch: ChangePatch = serde_json::from_str(&proposed_json).unwrap_or_default();
            patch.id = patch_id;
            patch.status = patch_status;
            patch.applied_at = patch_applied_at;
            patches.push(patch);
        }
        Ok(Some(ChangeBlueprint {
            id,
            title,
            summary,
            annotation_ids: serde_json::from_str(&annotation_ids_json).unwrap_or_default(),
            status,
            patches,
            created_by,
            applied_at,
            promoted_at,
            created_at,
            updated_at,
        }))
    }

    /// Lists Change Blueprints newest first, optionally filtered by status.
    pub fn list_change_blueprints(
        &self,
        root: &Path,
        filter: Option<&str>,
    ) -> Result<Vec<ChangeBlueprint>> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let filter = filter.map(str::trim).filter(|value| !value.is_empty());
        let (clause, exact) = match filter {
            None | Some("all") => ("", None),
            Some(status @ ("preview" | "applied" | "promoted" | "rejected" | "stale")) => {
                (" AND status = ?2", Some(status))
            }
            Some(other) => bail!("unknown change blueprint status filter: {other}"),
        };
        let sql = format!(
            "SELECT id FROM change_blueprints WHERE project_id = ?1{clause}
             ORDER BY created_at DESC, id DESC"
        );
        let mut statement = connection.prepare(&sql)?;
        let ids: Vec<String> = match exact {
            Some(status) => statement
                .query_map(params![project_id, status], |row| row.get(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?,
            None => statement
                .query_map(params![project_id], |row| row.get(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?,
        };
        let mut out = Vec::new();
        for id in ids {
            if let Some(blueprint) = Self::load_change_blueprint(&connection, project_id, &id)? {
                out.push(blueprint);
            }
        }
        Ok(out)
    }

    /// Reads one Change Blueprint with its patches.
    pub fn get_change_blueprint(&self, root: &Path, id: &str) -> Result<Option<ChangeBlueprint>> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        Self::load_change_blueprint(&connection, project_id, id)
    }

    /// Counts Change Blueprints by status.
    pub fn change_blueprint_counts(&self, root: &Path) -> Result<ChangeCounts> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let mut statement = connection.prepare(
            "SELECT status, COUNT(*) FROM change_blueprints WHERE project_id = ?1 GROUP BY status",
        )?;
        let rows = statement.query_map([project_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?;
        let mut counts = ChangeCounts::default();
        for row in rows {
            let (status, count) = row?;
            let count = usize::try_from(count).unwrap_or(0);
            match status.as_str() {
                "preview" => counts.preview = count,
                "applied" => counts.applied = count,
                "promoted" => counts.promoted = count,
                "rejected" => counts.rejected = count,
                "stale" => counts.stale = count,
                _ => {}
            }
        }
        Ok(counts)
    }

    /// Moves a Change Blueprint to a new status; `applied` also stamps patches.
    pub fn update_change_blueprint_status(
        &self,
        root: &Path,
        id: &str,
        status: &str,
    ) -> Result<Option<ChangeBlueprint>> {
        let status = status.trim().to_ascii_lowercase();
        if !matches!(
            status.as_str(),
            "preview" | "applied" | "promoted" | "rejected" | "stale"
        ) {
            bail!("unknown change blueprint status: {status}");
        }
        let now = Utc::now().to_rfc3339();
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let project_id = Self::project_id_in(&transaction, root)?;
        let exists: bool = transaction.query_row(
            "SELECT COUNT(*) FROM change_blueprints WHERE project_id = ?1 AND id = ?2",
            params![project_id, id],
            |row| row.get::<_, i64>(0),
        )? > 0;
        if !exists {
            return Ok(None);
        }
        match status.as_str() {
            "applied" => {
                transaction.execute(
                    "UPDATE change_blueprints
                     SET status = 'applied', applied_at = ?1, updated_at = ?1
                     WHERE project_id = ?2 AND id = ?3",
                    params![now, project_id, id],
                )?;
                transaction.execute(
                    "UPDATE change_blueprint_patches SET status = 'applied', applied_at = ?1
                     WHERE project_id = ?2 AND blueprint_id = ?3",
                    params![now, project_id, id],
                )?;
            }
            "promoted" => {
                transaction.execute(
                    "UPDATE change_blueprints
                     SET status = 'promoted', promoted_at = ?1, updated_at = ?1
                     WHERE project_id = ?2 AND id = ?3",
                    params![now, project_id, id],
                )?;
            }
            "rejected" | "stale" => {
                transaction.execute(
                    "UPDATE change_blueprints SET status = ?1, updated_at = ?2
                     WHERE project_id = ?3 AND id = ?4",
                    params![status, now, project_id, id],
                )?;
                if status == "stale" {
                    transaction.execute(
                        "UPDATE change_blueprint_patches SET status = 'stale'
                         WHERE project_id = ?1 AND blueprint_id = ?2 AND status = 'preview'",
                        params![project_id, id],
                    )?;
                }
            }
            _ => {
                transaction.execute(
                    "UPDATE change_blueprints SET status = ?1, updated_at = ?2
                     WHERE project_id = ?3 AND id = ?4",
                    params![status, now, project_id, id],
                )?;
            }
        }
        transaction.commit()?;
        drop(connection);
        self.get_change_blueprint(root, id)
    }

    /// Links one annotation to a Change Blueprint without changing its status.
    pub fn link_annotation_change(
        &self,
        root: &Path,
        annotation_id: &str,
        change_id: &str,
    ) -> Result<()> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        connection.execute(
            "UPDATE annotations SET change_id = ?1, updated_at = ?2
             WHERE project_id = ?3 AND id = ?4",
            params![
                change_id,
                Utc::now().to_rfc3339(),
                project_id,
                annotation_id
            ],
        )?;
        Ok(())
    }

    /// Returns the project's active goal and skill pointers.
    pub fn goal_state(&self, root: &Path) -> Result<GoalState> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        Self::load_goal_state(&connection, project_id)
    }

    /// Updates active goal/skill pointers; `Some("")` clears the active goal.
    pub fn set_goal_state(
        &self,
        root: &Path,
        active_goal_id: Option<&str>,
        active_skill_id: Option<&str>,
    ) -> Result<GoalState> {
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, root)?;
        let mut state = Self::load_goal_state(&tx, project_id)?;
        if let Some(goal_id) = active_goal_id {
            let goal_id = goal_id.trim();
            if goal_id.is_empty() {
                state.active_goal_id = None;
            } else {
                if Self::load_goal(&tx, project_id, goal_id)?.is_none() {
                    bail!("unknown goal: {goal_id}");
                }
                state.active_goal_id = Some(goal_id.to_owned());
            }
        }
        if let Some(skill_id) = active_skill_id {
            let skill_id = skill_id.trim();
            let skill_id = if skill_id.is_empty() {
                DEFAULT_SKILL_ID
            } else {
                skill_id
            };
            let exists = if skill_id == DEFAULT_SKILL_ID {
                true
            } else {
                tx.query_row(
                    "SELECT 1 FROM skills WHERE project_id = ?1 AND id = ?2",
                    params![project_id, skill_id],
                    |row| row.get::<_, i64>(0),
                )
                .optional()?
                .is_some()
            };
            if !exists {
                bail!("unknown skill: {skill_id}");
            }
            state.active_skill_id = skill_id.to_owned();
        }
        let now = Utc::now().to_rfc3339();
        Self::write_goal_state(&tx, project_id, &state, &now)?;
        tx.commit()?;
        drop(connection);
        self.sync_goal_file(root)?;
        Ok(state)
    }

    /// Materializes the active approved goal at `.agents/goals/GOAL.md` for agents to read.
    pub fn sync_goal_file(&self, root: &Path) -> Result<()> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let state = Self::load_goal_state(&connection, project_id)?;
        let goal = match state.active_goal_id.as_deref() {
            Some(goal_id) => Self::load_goal(&connection, project_id, goal_id)?,
            None => None,
        };
        drop(connection);
        write_goal_file(Path::new(&canonical_root(root)?), goal.as_ref())
    }

    /// Assembles the active goal, skill, latest plan and proposals for prompt injection.
    pub fn goal_context(&self, root: &Path) -> Result<GoalContext> {
        let state = self.goal_state(root)?;
        let goals = self.list_goals(root)?;
        let skills = self.list_skills(root)?;
        let goal = match &state.active_goal_id {
            Some(id) => self.get_goal(root, id)?,
            None => None,
        };
        let skill = skills
            .iter()
            .find(|skill| skill.id == state.active_skill_id)
            .cloned()
            .unwrap_or_else(default_skill);
        let mut goal_context = GoalContext {
            state,
            goal,
            skill,
            plan: None,
            proposals: Vec::new(),
            goals,
            skills,
        };
        if let Some(goal) = &goal_context.goal {
            goal_context.proposals = self
                .goal_revisions(root, &goal.id)?
                .into_iter()
                .filter(|revision| revision.status == "proposed")
                .collect();
            goal_context.plan = self.plans_for_goal(root, &goal.id)?.pop();
        }
        Ok(goal_context)
    }

    /// Lists every plan in the project.
    pub fn list_plans(&self, root: &Path) -> Result<Vec<PlanRecord>> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let mut statement = connection.prepare(
            "SELECT id FROM plans WHERE project_id = ?1 ORDER BY created_at ASC, id ASC",
        )?;
        let ids = statement
            .query_map([project_id], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut plans = Vec::new();
        for id in ids {
            if let Some(plan) = Self::load_plan(&connection, project_id, &id)? {
                plans.push(plan);
            }
        }
        Ok(plans)
    }

    /// Lists plans for one goal, oldest update first so the last item is the latest plan.
    pub fn plans_for_goal(&self, root: &Path, goal_id: &str) -> Result<Vec<PlanRecord>> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        let mut statement = connection.prepare(
            "SELECT id FROM plans WHERE project_id = ?1 AND goal_id = ?2
             ORDER BY updated_at ASC, id ASC",
        )?;
        let ids = statement
            .query_map(params![project_id, goal_id], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut plans = Vec::new();
        for id in ids {
            if let Some(plan) = Self::load_plan(&connection, project_id, &id)? {
                plans.push(plan);
            }
        }
        Ok(plans)
    }

    /// Reads one plan by id.
    pub fn get_plan(&self, root: &Path, plan_id: &str) -> Result<Option<PlanRecord>> {
        let connection = self.lock();
        let project_id = Self::project_id_in(&connection, root)?;
        Self::load_plan(&connection, project_id, plan_id)
    }

    /// Creates or replaces a plan after validating goal, skill and patch references.
    pub fn save_plan(&self, root: &Path, plan: &PlanRecord) -> Result<PlanRecord> {
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, root)?;
        let state = Self::load_goal_state(&tx, project_id)?;
        let goal_id = if plan.goal_id.trim().is_empty() {
            state
                .active_goal_id
                .clone()
                .ok_or_else(|| anyhow!("goalId is required; import a goal first"))?
        } else {
            plan.goal_id.trim().to_owned()
        };
        let goal = Self::load_goal(&tx, project_id, &goal_id)?
            .ok_or_else(|| anyhow!("unknown goal: {goal_id}"))?;
        let skill_id = if plan.skill_id.trim().is_empty() {
            state.active_skill_id.clone()
        } else {
            plan.skill_id.trim().to_owned()
        };
        let skill_ok = if skill_id == DEFAULT_SKILL_ID {
            true
        } else {
            tx.query_row(
                "SELECT 1 FROM skills WHERE project_id = ?1 AND id = ?2",
                params![project_id, skill_id],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
            .is_some()
        };
        if !skill_ok {
            bail!("unknown skill: {skill_id}");
        }
        let plan_id = if plan.id.trim().is_empty() {
            new_assistant_id("plan")
        } else {
            plan.id.trim().to_owned()
        };
        if !plan_id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
        {
            bail!("plan id {plan_id:?} is not URL-safe");
        }
        let mut known_schemas = BTreeSet::new();
        {
            let mut statement = tx.prepare("SELECT id FROM schemas WHERE project_id = ?1")?;
            for id in statement.query_map([project_id], |row| row.get::<_, String>(0))? {
                known_schemas.insert(id?);
            }
        }
        let mut known_drafts = BTreeSet::new();
        {
            let mut statement =
                tx.prepare("SELECT id FROM draft_functions WHERE project_id = ?1")?;
            for id in statement.query_map([project_id], |row| row.get::<_, String>(0))? {
                known_drafts.insert(id?);
            }
        }
        let mut patches = Vec::new();
        let mut patch_ids = BTreeSet::new();
        for (index, raw) in plan.patches.iter().enumerate() {
            let title = raw.title.trim();
            if title.is_empty() {
                bail!("patch {} needs a title", index + 1);
            }
            let id = if raw.id.trim().is_empty() {
                new_assistant_id("patch")
            } else {
                raw.id.trim().to_owned()
            };
            if !id
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
            {
                bail!("patch id {id:?} is not URL-safe");
            }
            if !patch_ids.insert(id.clone()) {
                bail!("duplicate patch id: {id}");
            }
            let status = if raw.status.trim().is_empty() {
                "planned"
            } else {
                raw.status.trim()
            };
            if !matches!(status, "planned" | "in_progress" | "done") {
                bail!("patch {id} has unknown status: {status}");
            }
            let mut schema_ids = Vec::new();
            for schema_id in &raw.schema_ids {
                let schema_id = schema_id.trim();
                if schema_id.is_empty() {
                    continue;
                }
                if !known_schemas.contains(schema_id) {
                    bail!("patch {id} references unknown schema: {schema_id}");
                }
                schema_ids.push(schema_id.to_owned());
            }
            let mut draft_ids = Vec::new();
            for draft_id in &raw.draft_ids {
                let draft_id = draft_id.trim();
                if draft_id.is_empty() {
                    continue;
                }
                if !known_drafts.contains(draft_id) {
                    bail!("patch {id} references unknown draft: {draft_id}");
                }
                draft_ids.push(draft_id.to_owned());
            }
            let depends_on = normalize_string_list(raw.depends_on.clone());
            patches.push(PlanPatch {
                id,
                title: title.to_owned(),
                summary: raw.summary.trim().to_owned(),
                status: status.to_owned(),
                schema_ids,
                draft_ids,
                depends_on,
            });
        }
        for patch in &patches {
            for dependency in &patch.depends_on {
                if dependency == &patch.id {
                    bail!("patch {} cannot depend on itself", patch.id);
                }
                if !patch_ids.contains(dependency) {
                    bail!("patch {} depends on unknown patch: {dependency}", patch.id);
                }
            }
        }
        let now = Utc::now().to_rfc3339();
        let existing_created_at: Option<String> = tx
            .query_row(
                "SELECT created_at FROM plans WHERE project_id = ?1 AND id = ?2",
                params![project_id, plan_id],
                |row| row.get(0),
            )
            .optional()?;
        let created_at = existing_created_at.unwrap_or_else(|| now.clone());
        let title = if plan.title.trim().is_empty() {
            format!("Plan for {}", goal.title)
        } else {
            plan.title.trim().to_owned()
        };
        let summary = plan.summary.trim().to_owned();
        let goal_revision = if plan.goal_revision > 0 {
            plan.goal_revision
        } else {
            goal.revision
        };
        tx.execute(
            "INSERT INTO plans
             (project_id, id, goal_id, goal_revision, skill_id, title, summary, created_at,
              updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(project_id, id) DO UPDATE SET
                goal_id = excluded.goal_id,
                goal_revision = excluded.goal_revision,
                skill_id = excluded.skill_id,
                title = excluded.title,
                summary = excluded.summary,
                updated_at = excluded.updated_at",
            params![
                project_id,
                plan_id,
                goal_id,
                goal_revision,
                skill_id,
                title,
                summary,
                created_at,
                now,
            ],
        )?;
        tx.execute(
            "DELETE FROM plan_patches WHERE project_id = ?1 AND plan_id = ?2",
            params![project_id, plan_id],
        )?;
        for (position, patch) in patches.iter().enumerate() {
            tx.execute(
                "INSERT INTO plan_patches
                 (project_id, plan_id, id, position, title, summary, status, schema_ids_json,
                  draft_ids_json, depends_on_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    project_id,
                    plan_id,
                    patch.id,
                    position as i64,
                    patch.title,
                    patch.summary,
                    patch.status,
                    serde_json::to_string(&patch.schema_ids)?,
                    serde_json::to_string(&patch.draft_ids)?,
                    serde_json::to_string(&patch.depends_on)?,
                ],
            )?;
        }
        tx.commit()?;
        Ok(PlanRecord {
            id: plan_id,
            goal_id,
            goal_revision,
            skill_id,
            title,
            summary,
            patches,
            created_at,
            updated_at: now,
        })
    }

    /// Deletes one plan and its patches.
    pub fn delete_plan(&self, root: &Path, plan_id: &str) -> Result<bool> {
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        let project_id = Self::project_id_in(&tx, root)?;
        tx.execute(
            "DELETE FROM plan_patches WHERE project_id = ?1 AND plan_id = ?2",
            params![project_id, plan_id],
        )?;
        let deleted = tx.execute(
            "DELETE FROM plans WHERE project_id = ?1 AND id = ?2",
            params![project_id, plan_id],
        )?;
        tx.commit()?;
        Ok(deleted > 0)
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.connection
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Validates and trims an optional anchor; an empty anchor stores nothing.
fn normalize_annotation_anchor(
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
fn annotation_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Annotation> {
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
    })
}

/// Maps one annotation reply row (columns in canonical order) to the model.
fn annotation_reply_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<AnnotationReply> {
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

/// Parses a JSON string-array column, falling back to an empty list for legacy rows.
fn parse_string_list(text: &str) -> Vec<String> {
    serde_json::from_str(text).unwrap_or_default()
}

/// Trims, drops empty and deduplicates string lists while preserving order.
fn normalize_string_list(items: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in items {
        let item = item.trim().to_owned();
        if !item.is_empty() && seen.insert(item.clone()) {
            out.push(item);
        }
    }
    out
}

/// Writes one project skill as `.agents/skills/<slug>/SKILL.md` so coding agents discover it.
fn write_skill_file(project_root: &Path, skill: &SkillRecord) -> Result<()> {
    let slug = skill_folder_slug(skill);
    let directory = project_root.join(".agents").join("skills").join(&slug);
    fs::create_dir_all(&directory)
        .with_context(|| format!("creating skill folder {}", directory.display()))?;
    let description = if skill.description.trim().is_empty() {
        skill.name.trim()
    } else {
        skill.description.trim()
    };
    let description_yaml = serde_json::to_string(description)?;
    let body = format!(
        "---\nname: {slug}\ndescription: {description_yaml}\n---\n\n# {}\n\n{}\n",
        skill.name.trim(),
        skill.instructions.trim()
    );
    let path = directory.join("SKILL.md");
    if fs::read_to_string(&path).ok().as_deref() != Some(body.as_str()) {
        fs::write(&path, body).with_context(|| format!("writing skill file {}", path.display()))?;
    }
    let legacy = skill_slug(&skill.id);
    if legacy != slug {
        remove_skill_folder(project_root, &legacy);
    }
    Ok(())
}

/// Materializes every skill of one project into its `.agents/skills` folder.
fn sync_skill_files(project_root: &Path, skills: &[SkillRecord]) -> Result<()> {
    for skill in skills {
        write_skill_file(project_root, skill)?;
        if !skill.builtin {
            let current = skill_folder_slug(skill);
            let legacy = skill_slug(&skill.id);
            if legacy != current {
                remove_skill_folder(project_root, &legacy);
            }
        }
    }
    Ok(())
}

/// Removes one managed skill folder by slug when it exists.
fn remove_skill_folder(project_root: &Path, slug: &str) {
    let directory = project_root.join(".agents").join("skills").join(slug);
    if directory.is_dir() {
        let _ = fs::remove_dir_all(directory);
    }
}

/// Drops a leading Markdown heading or plain line that only repeats the goal title.
fn goal_intent_body(intent: &str, title: &str) -> String {
    let normalized = intent.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    if let Some(first) = lines.iter().position(|line| !line.trim().is_empty()) {
        let trimmed = lines[first].trim();
        let label = trimmed
            .strip_prefix('#')
            .map(|rest| rest.trim_start_matches('#').trim())
            .unwrap_or(trimmed)
            .trim_matches(&['*', '_', '`', '~'][..])
            .trim();
        if label.eq_ignore_ascii_case(title.trim()) {
            return lines[first + 1..].join("\n").trim().to_owned();
        }
    }
    normalized.trim().to_owned()
}

/// Markdown body written to `.agents/goals/GOAL.md` for the active goal.
fn goal_file_body(goal: &GoalRecord) -> String {
    let mut out = format!("# {}\n", goal.title.trim());
    let body = goal_intent_body(&goal.intent, &goal.title);
    if !body.is_empty() {
        out.push_str(&format!("\n{body}\n"));
    }
    if !goal.constraints.is_empty() {
        out.push_str("\n## Constraints\n");
        for constraint in &goal.constraints {
            out.push_str(&format!("- {}\n", constraint.trim()));
        }
    }
    out
}

/// Syncs `.agents/goals/GOAL.md`: writes the active goal or removes a stale file.
fn write_goal_file(project_root: &Path, goal: Option<&GoalRecord>) -> Result<()> {
    let path = project_root.join(GOAL_FILE_PATH);
    match goal {
        Some(goal) => {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)
                    .with_context(|| format!("creating goal folder {}", parent.display()))?;
            }
            let body = goal_file_body(goal);
            if fs::read_to_string(&path).ok().as_deref() != Some(body.as_str()) {
                fs::write(&path, body)
                    .with_context(|| format!("writing goal file {}", path.display()))?;
            }
        }
        None => {
            if path.exists() {
                fs::remove_file(&path)
                    .with_context(|| format!("removing stale goal file {}", path.display()))?;
            }
        }
    }
    Ok(())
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

/// Looks up a project row by canonical root, or `None` when it is not registered.
fn project_id_for(connection: &Connection, key: &str) -> Result<Option<i64>> {
    Ok(connection
        .query_row("SELECT id FROM projects WHERE root = ?1", [key], |row| {
            row.get(0)
        })
        .optional()?)
}

/// One function row read before a rescan replaces the graph.
struct StoredFunction {
    id: String,
    name: String,
    file_path: String,
    line: i64,
    ast_hash: String,
    source_code: String,
    description: String,
}

/// One step row read before a rescan replaces the graph.
struct StoredStep {
    id: String,
    code_hash: Option<String>,
    code: String,
}

/// One classified row waiting to be written to the change ledger.
struct PendingGraphChange {
    function_id: String,
    function_name: String,
    file_path: String,
    change_kind: String,
    added_lines: i64,
    removed_lines: i64,
    diff_text: Option<String>,
    prev_ast_hash: Option<String>,
    next_ast_hash: Option<String>,
    changed_step_ids_json: Option<String>,
}

/// Reads the stored function rows in graph order, before they are deleted.
fn load_stored_functions(
    transaction: &rusqlite::Transaction<'_>,
    project_id: i64,
) -> Result<Vec<StoredFunction>> {
    let mut statement = transaction.prepare(
        "SELECT id, name, file_path, line, ast_hash, source_code, description
         FROM functions WHERE project_id = ?1 ORDER BY position",
    )?;
    let rows = statement.query_map([project_id], |row| {
        Ok(StoredFunction {
            id: row.get(0)?,
            name: row.get(1)?,
            file_path: row.get(2)?,
            line: row.get(3)?,
            ast_hash: row.get(4)?,
            source_code: row.get(5)?,
            description: row.get(6)?,
        })
    })?;
    let mut functions = Vec::new();
    for row in rows {
        functions.push(row?);
    }
    Ok(functions)
}

/// Reads one function's stored steps for the changed-step LCS.
fn load_stored_steps(
    transaction: &rusqlite::Transaction<'_>,
    project_id: i64,
    function_id: &str,
) -> Result<Vec<StoredStep>> {
    let mut statement = transaction.prepare(
        "SELECT id, code_hash, code FROM steps
         WHERE project_id = ?1 AND function_id = ?2 ORDER BY position",
    )?;
    let rows = statement.query_map(params![project_id, function_id], |row| {
        Ok(StoredStep {
            id: row.get(0)?,
            code_hash: row.get(1)?,
            code: row.get(2)?,
        })
    })?;
    let mut steps = Vec::new();
    for row in rows {
        steps.push(row?);
    }
    Ok(steps)
}

/// Classifies old versus new functions by stable id, then pairs leftover rows.
///
/// Id join wins: an equal id with a new AST hash is `modified`, an equal hash with
/// new source text is `formatted` and an equal hash/source with a new file is
/// `moved`. A line-only shift is deliberately not a ledger row, but it still
/// returns `dirty = true` so the caller rewrites the rows instead of keeping
/// stale line numbers. Leftover pairs with equal name and AST hash are the same
/// function under a new id, so they become `moved` instead of one removal plus
/// one addition. The returned flag means "the stored rows differ even though the
/// ledger is empty".
fn classify_graph_changes(
    transaction: &rusqlite::Transaction<'_>,
    project_id: Option<i64>,
    old_functions: &[StoredFunction],
    new_functions: &[FnRecord],
) -> Result<(Vec<PendingGraphChange>, bool)> {
    let mut old_by_id: BTreeMap<&str, usize> = BTreeMap::new();
    for (index, function) in old_functions.iter().enumerate() {
        old_by_id.insert(function.id.as_str(), index);
    }
    let mut consumed = vec![false; old_functions.len()];
    let mut changes = Vec::new();
    let mut new_only = Vec::new();
    let mut dirty = old_functions
        .iter()
        .map(|function| function.id.as_str())
        .ne(new_functions.iter().map(|function| function.id.as_str()));

    for function in new_functions {
        match old_by_id.get(function.id.as_str()) {
            Some(&index) => {
                consumed[index] = true;
                let old = &old_functions[index];
                // Line-only shifts are metadata, not a change worth a badge, but
                // they must still be written back or the stored line goes stale.
                if old.line != function.line as i64 {
                    dirty = true;
                }
                // A description edit does not touch source or ast hash; it still
                // has to invalidate the served graph.
                if old.description != function.description {
                    dirty = true;
                }
                let kind = if old.ast_hash != function.ast_hash {
                    Some("modified")
                } else if old.source_code != function.source_code {
                    Some("formatted")
                } else if old.file_path != function.file_path {
                    Some("moved")
                } else {
                    None
                };
                if let Some(kind) = kind {
                    changes.push(build_graph_change(
                        transaction,
                        project_id,
                        Some(old),
                        Some(function),
                        kind,
                    )?);
                }
            }
            None => new_only.push(function),
        }
    }

    let mut old_only: Vec<usize> = (0..old_functions.len())
        .filter(|index| !consumed[*index])
        .collect();
    for function in new_only {
        let paired = old_only.iter().position(|index| {
            let old = &old_functions[*index];
            old.name == function.name && old.ast_hash == function.ast_hash
        });
        match paired {
            Some(position) => {
                let old_index = old_only.remove(position);
                changes.push(build_graph_change(
                    transaction,
                    project_id,
                    Some(&old_functions[old_index]),
                    Some(function),
                    "moved",
                )?);
            }
            None => changes.push(build_graph_change(
                transaction,
                project_id,
                None,
                Some(function),
                "added",
            )?),
        }
    }
    for index in old_only {
        changes.push(build_graph_change(
            transaction,
            project_id,
            Some(&old_functions[index]),
            None,
            "removed",
        )?);
    }
    Ok((changes, dirty))
}

/// Builds one ledger row, including its bounded diff and changed step ids.
fn build_graph_change(
    transaction: &rusqlite::Transaction<'_>,
    project_id: Option<i64>,
    old: Option<&StoredFunction>,
    new: Option<&FnRecord>,
    change_kind: &str,
) -> Result<PendingGraphChange> {
    let old_source = old
        .map(|function| function.source_code.as_str())
        .unwrap_or("");
    let new_source = new
        .map(|function| function.source_code.as_str())
        .unwrap_or("");
    let (added_lines, removed_lines, diff_text) = line_diff(old_source, new_source);
    let changed_step_ids_json = match (change_kind, old, new, project_id) {
        ("modified" | "moved" | "formatted", Some(old), Some(new), Some(project_id)) => {
            let old_steps = load_stored_steps(transaction, project_id, &old.id)?;
            changed_step_ids_json(&old_steps, &new.steps)
        }
        _ => None,
    };
    Ok(PendingGraphChange {
        function_id: new
            .map(|function| function.id.clone())
            .or_else(|| old.map(|function| function.id.clone()))
            .unwrap_or_default(),
        function_name: new
            .map(|function| function.name.clone())
            .or_else(|| old.map(|function| function.name.clone()))
            .unwrap_or_default(),
        file_path: new
            .map(|function| function.file_path.clone())
            .or_else(|| old.map(|function| function.file_path.clone()))
            .unwrap_or_default(),
        change_kind: change_kind.to_owned(),
        added_lines,
        removed_lines,
        diff_text,
        prev_ast_hash: old.map(|function| function.ast_hash.clone()),
        next_ast_hash: new.map(|function| function.ast_hash.clone()),
        changed_step_ids_json,
    })
}

/// Step cap for the changed-step LCS.
///
/// The table is O(old × new); past 400 steps a rescan would spend more memory and
/// time than the UI hint is worth, so the ledger stores no step ids instead.
const MAX_STEP_LCS: usize = 400;

/// Step identity for the change LCS: the code hash when present, else normalized code.
fn step_lcs_key(code_hash: Option<&str>, code: &str) -> String {
    match code_hash {
        Some(hash) => format!("hash:{hash}"),
        None => format!(
            "code:{}",
            code.split_whitespace().collect::<Vec<_>>().join(" ")
        ),
    }
}

/// JSON `{"added":[…],"removed":[…]}` for a changed function, or `None`.
fn changed_step_ids_json(old: &[StoredStep], new: &[Step]) -> Option<String> {
    if old.len() > MAX_STEP_LCS || new.len() > MAX_STEP_LCS {
        return None;
    }
    let old_keys: Vec<String> = old
        .iter()
        .map(|step| step_lcs_key(step.code_hash.as_deref(), &step.code))
        .collect();
    let new_keys: Vec<String> = new
        .iter()
        .map(|step| step_lcs_key(step.code_hash.as_deref(), &step.code))
        .collect();
    let matches = lcs_pairs(&old_keys, &new_keys);
    let matched_old: BTreeSet<usize> = matches.iter().map(|(old, _)| *old).collect();
    let matched_new: BTreeSet<usize> = matches.iter().map(|(_, new)| *new).collect();
    let removed: Vec<&str> = old
        .iter()
        .enumerate()
        .filter(|(index, _)| !matched_old.contains(index))
        .map(|(_, step)| step.id.as_str())
        .collect();
    let added: Vec<&str> = new
        .iter()
        .enumerate()
        .filter(|(index, _)| !matched_new.contains(index))
        .map(|(_, step)| step.id.as_str())
        .collect();
    if added.is_empty() && removed.is_empty() {
        return None;
    }
    serde_json::to_string(&serde_json::json!({ "added": added, "removed": removed })).ok()
}

/// Index pairs of one longest common subsequence, shared by steps and source lines.
fn lcs_pairs<T: Eq>(old: &[T], new: &[T]) -> Vec<(usize, usize)> {
    let rows = old.len();
    let cols = new.len();
    if rows == 0 || cols == 0 {
        return Vec::new();
    }
    let width = cols + 1;
    let mut table = vec![0u32; (rows + 1) * width];
    for row in (0..rows).rev() {
        for col in (0..cols).rev() {
            table[row * width + col] = if old[row] == new[col] {
                table[(row + 1) * width + col + 1] + 1
            } else {
                table[(row + 1) * width + col].max(table[row * width + col + 1])
            };
        }
    }
    let mut pairs = Vec::new();
    let (mut row, mut col) = (0, 0);
    while row < rows && col < cols {
        if old[row] == new[col] {
            pairs.push((row, col));
            row += 1;
            col += 1;
        } else if table[(row + 1) * width + col] >= table[row * width + col + 1] {
            row += 1;
        } else {
            col += 1;
        }
    }
    pairs
}

/// Line cap for the source diff; the LCS table is quadratic, so larger functions
/// still get line counts but no stored diff text.
const MAX_DIFF_LINES: usize = 1200;
/// Hard cap on one stored diff, keeping ledger rows small.
const MAX_DIFF_CHARS: usize = 4000;
/// Marker appended when a diff does not fit the cap.
const DIFF_TRUNCATED: &str = "[... diff truncated ...]\n";

/// LCS line diff returning added/removed counts and a bounded unified diff.
fn line_diff(old: &str, new: &str) -> (i64, i64, Option<String>) {
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();
    if old_lines.len() > MAX_DIFF_LINES || new_lines.len() > MAX_DIFF_LINES {
        if old == new {
            return (0, 0, None);
        }
        return (
            new_lines.len() as i64,
            old_lines.len() as i64,
            Some(format!("--- previous\n+++ current\n{DIFF_TRUNCATED}")),
        );
    }
    let matches = lcs_pairs(&old_lines, &new_lines);
    let mut operations: Vec<(char, &str)> = Vec::new();
    let (mut old_index, mut new_index) = (0, 0);
    let mut sentinel = matches;
    sentinel.push((old_lines.len(), new_lines.len()));
    for (match_old, match_new) in sentinel {
        while old_index < match_old {
            operations.push(('-', old_lines[old_index]));
            old_index += 1;
        }
        while new_index < match_new {
            operations.push(('+', new_lines[new_index]));
            new_index += 1;
        }
        if match_old < old_lines.len() {
            operations.push((' ', old_lines[match_old]));
            old_index = match_old + 1;
            new_index = match_new + 1;
        }
    }
    let added = operations
        .iter()
        .filter(|(prefix, _)| *prefix == '+')
        .count() as i64;
    let removed = operations
        .iter()
        .filter(|(prefix, _)| *prefix == '-')
        .count() as i64;
    if added == 0 && removed == 0 {
        return (0, 0, None);
    }
    let mut text = String::from("--- previous\n+++ current\n");
    let budget = MAX_DIFF_CHARS.saturating_sub(DIFF_TRUNCATED.len());
    let mut truncated = false;
    for (prefix, line) in &operations {
        let entry = format!("{prefix}{line}\n");
        if text.len() + entry.len() > budget {
            truncated = true;
            break;
        }
        text.push_str(&entry);
    }
    if truncated {
        text.push_str(DIFF_TRUNCATED);
    }
    (added, removed, Some(text))
}

/// Collects every schema id already stored for a project.
fn known_schema_ids(connection: &Connection, project_id: i64) -> Result<BTreeSet<String>> {
    let mut statement = connection.prepare("SELECT id FROM schemas WHERE project_id = ?1")?;
    let rows = statement.query_map([project_id], |row| row.get::<_, String>(0))?;
    let mut ids = BTreeSet::new();
    for row in rows {
        ids.insert(row?);
    }
    Ok(ids)
}

/// Collects every draft id already stored for a project, optionally keeping one id.
fn known_draft_ids(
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
fn validate_relation_targets(schema: &SchemaRecord, known: &BTreeSet<String>) -> Result<()> {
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
fn validate_draft_edge_targets(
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
fn insert_schema_children(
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
fn merge_scanned_schema(existing: &SchemaRecord, candidate: &SchemaRecord) -> SchemaRecord {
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
fn load_project_schemas(connection: &Connection, project_id: i64) -> Result<Vec<SchemaRecord>> {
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
fn load_schema_fields(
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
fn load_schema_relations(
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

/// Writes ordered input, step and edge rows for an already-written draft row.
fn insert_draft_children(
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
fn load_draft_inputs(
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
fn load_draft_steps(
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
fn load_draft_edges(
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

/// Trims one session owner key, rejecting an empty key.
fn normalize_session_owner(owner_key: &str) -> Result<String> {
    let owner = owner_key.trim();
    if owner.is_empty() {
        bail!("assistant session owner must not be empty");
    }
    Ok(owner.to_owned())
}

/// Reads one session by scope and owner, or `None` when it has never been created.
fn read_assistant_session(
    connection: &Connection,
    scope_id: &str,
    owner_key: &str,
) -> Result<Option<AssistantSession>> {
    // Existing callers pass canonical main or normalized owners; normalize here too
    // so a direct read with surrounding whitespace still resolves the same row.
    let owner_key = normalize_session_owner(owner_key)?;
    Ok(connection
        .query_row(
            "SELECT id, scope_id, owner_key, culture_notes, compaction_mode, token_ceiling,
                    focus_seq, created_at, updated_at
             FROM assistant_sessions WHERE scope_id = ?1 AND owner_key = ?2",
            params![scope_id, owner_key],
            map_assistant_session,
        )
        .optional()?)
}

/// Maps one `assistant_sessions` row without hiding column mistakes.
fn map_assistant_session(row: &rusqlite::Row<'_>) -> rusqlite::Result<AssistantSession> {
    Ok(AssistantSession {
        id: row.get(0)?,
        scope_id: row.get(1)?,
        owner_key: row.get(2)?,
        culture_notes: row.get(3)?,
        compaction_mode: row.get(4)?,
        token_ceiling: row.get(5)?,
        focus_seq: row.get(6)?,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

/// Maps one `assistant_messages` row in the shared column order.
fn map_assistant_message(row: &rusqlite::Row<'_>) -> rusqlite::Result<AssistantMessage> {
    Ok(AssistantMessage {
        id: row.get(0)?,
        session_id: row.get(1)?,
        seq: row.get(2)?,
        role: row.get(3)?,
        content: row.get(4)?,
        status: row.get(5)?,
        actions_json: row.get(6)?,
        source_msg_id: row.get(7)?,
        reply_to_seq: row.get(8)?,
        reply_snippet: row.get(9)?,
        model: row.get(10)?,
        usage_json: row.get(11)?,
        duration_ms: row.get(12)?,
        created_at: row.get(13)?,
        origin: row.get(14)?,
    })
}

/// Maps one `agent_scopes` row in the shared column order.
fn map_agent_scope(row: &rusqlite::Row<'_>) -> rusqlite::Result<AgentScope> {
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
fn map_agent_session(row: &rusqlite::Row<'_>) -> rusqlite::Result<AgentSession> {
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

/// Maps one `turns` row in the shared column order.
fn map_turn_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<TurnRecord> {
    Ok(TurnRecord {
        id: row.get(0)?,
        project_scope_id: row.get(1)?,
        owner_key: row.get(2)?,
        origin: row.get(3)?,
        owner_kind: row.get(4)?,
        status: row.get(5)?,
        queued_at: row.get(6)?,
        started_at: row.get(7)?,
        finished_at: row.get(8)?,
        assistant_session_id: row.get(9)?,
        user_seq: row.get(10)?,
        assistant_seq: row.get(11)?,
        scope_id: row.get(12)?,
        error: row.get(13)?,
        updated_at: row.get(14)?,
    })
}

/// Maps one `session_inbox` row in the shared column order.
fn map_session_inbox_item(row: &rusqlite::Row<'_>) -> rusqlite::Result<SessionInboxItem> {
    Ok(SessionInboxItem {
        id: row.get(0)?,
        assistant_session_id: row.get(1)?,
        project_scope_id: row.get(2)?,
        owner_key: row.get(3)?,
        seq: row.get(4)?,
        delivery: row.get(5)?,
        text: row.get(6)?,
        request_json: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

/// Maps one `watcher_profiles` row in the shared column order.
fn map_watcher_profile(row: &rusqlite::Row<'_>) -> rusqlite::Result<WatcherProfile> {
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
fn map_watcher_scope_state(row: &rusqlite::Row<'_>) -> rusqlite::Result<WatcherScopeState> {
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

/// Maps one `open_findings` row in the shared column order.
fn map_open_finding(row: &rusqlite::Row<'_>) -> rusqlite::Result<OpenFinding> {
    Ok(OpenFinding {
        project_scope_id: row.get(0)?,
        watcher_id: row.get(1)?,
        finding_key: row.get(2)?,
        severity: row.get(3)?,
        title: row.get(4)?,
        detail: row.get(5)?,
        created_at: row.get(6)?,
        resolved_at: row.get(7)?,
    })
}

/// Maps one `engine_sessions` row in the shared column order.
fn map_engine_session(row: &rusqlite::Row<'_>) -> rusqlite::Result<EngineSessionBinding> {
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
fn map_agent_event(row: &rusqlite::Row<'_>) -> rusqlite::Result<AgentEvent> {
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

/// Maps one `symbol_breadcrumbs` row in the shared column order.
fn map_symbol_breadcrumb(row: &rusqlite::Row<'_>) -> rusqlite::Result<SymbolBreadcrumb> {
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

/// Selects one inclusive seq window oldest-first for a recall lookup.
fn select_assistant_range(
    connection: &Connection,
    session_id: &str,
    from: i64,
    to: i64,
) -> Result<Vec<AssistantMessage>> {
    let mut statement = connection.prepare(
        "SELECT id, session_id, seq, role, content, status, actions_json, source_msg_id,
                reply_to_seq, reply_snippet, model, usage_json, duration_ms,
                created_at, origin
         FROM assistant_messages
         WHERE session_id = ?1 AND seq BETWEEN ?2 AND ?3
         ORDER BY seq ASC",
    )?;
    let rows = statement.query_map(params![session_id, from, to], map_assistant_message)?;
    let mut messages = Vec::new();
    for row in rows {
        messages.push(row?);
    }
    Ok(messages)
}

/// Keeps chronological rows until the recall budget, always keeping the first.
fn cap_recall(messages: Vec<AssistantMessage>) -> Vec<AssistantMessage> {
    let mut kept = Vec::new();
    let mut used = 0usize;
    for message in messages {
        let cost = (message.content.chars().count() + 3) / 4;
        if !kept.is_empty() && used + cost > RECALL_TOKEN_CAP {
            break;
        }
        used += cost;
        kept.push(message);
    }
    kept
}

/// Escapes LIKE wildcards so a user query only matches its literal text.
fn escape_like(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if matches!(character, '\\' | '%' | '_') {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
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
