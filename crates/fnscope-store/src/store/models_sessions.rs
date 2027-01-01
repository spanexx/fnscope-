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
    /// `queued`, `running`, `waiting`, `suspended`, `completed`, `interrupted`, `failed` or `cancelled`.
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
    /// `plan` or `build` (legacy `orchestrator` rows read as `build`).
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
