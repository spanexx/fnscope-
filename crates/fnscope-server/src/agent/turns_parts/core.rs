use fnscope_agent::CancelToken;
use fnscope_store::{Store, TurnRecord};
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::oneshot;

use super::helpers::*;
use super::lease::TurnLease;
use super::runtime::*;

/// Who requested a turn; drives busy-queue policy and stop notice wording.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnerKind {
    /// Human action in the UI or API.
    Human,
    /// Automatic or human-triggered watcher work.
    Watcher,
    /// A durable worker session owned by a parent turn.
    Subagent,
    /// Reserved for background/system turns.
    System,
}

impl OwnerKind {
    /// Stable store value for the turn row.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Watcher => "watcher",
            Self::Subagent => "subagent",
            Self::System => "system",
        }
    }
}

/// Queue/interrupt policy visible to clients for one turn owner.
fn turn_policy(owner_kind: &str) -> (&'static str, &'static str) {
    match owner_kind {
        "human" => ("preempt_watchers", "human_priority"),
        "watcher" => ("queue", "preemptible"),
        "subagent" => ("queue", "parent_cancel"),
        _ => ("queue", "cancelled_on_restart"),
    }
}

/// Public turn metadata exposed in responses and status routes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnInfo {
    pub id: String,
    pub project_scope_id: String,
    pub owner_key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    pub owner_kind: String,
    pub status: String,
    pub queue_policy: String,
    pub interrupt_policy: String,
    pub queued_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
}

impl From<TurnRecord> for TurnInfo {
    fn from(row: TurnRecord) -> Self {
        let (queue_policy, interrupt_policy) = turn_policy(&row.owner_kind);
        Self {
            id: row.id,
            project_scope_id: row.project_scope_id,
            owner_key: row.owner_key,
            origin: row.origin,
            owner_kind: row.owner_kind,
            status: row.status,
            queue_policy: queue_policy.to_owned(),
            interrupt_policy: interrupt_policy.to_owned(),
            queued_at: row.queued_at,
            started_at: row.started_at,
        }
    }
}

/// Why a queued turn never started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnCancelReason {
    /// A human turn took over the conversation.
    Human,
    /// The explicit turn-cancel route removed the queued entry.
    User,
    /// The project was removed or broadly cancelled.
    Project,
}

impl TurnCancelReason {
    /// Stop reason string used by watcher notices.
    pub fn stop_reason(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::User => "cancelled",
            Self::Project => "cancelled",
        }
    }
}

/// Active/queued snapshot for one conversation.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationStatus {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_turn: Option<TurnInfo>,
    pub queued: Vec<TurnInfo>,
}

/// The human route could not start because another human turn owns the conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnBusy {
    /// The turn that must finish or be stopped first.
    pub active: TurnInfo,
}

/// Canonical controller key for one conversation (project root + owner).
pub fn conversation_key(project_scope_id: &str, owner_key: &str) -> String {
    format!("{project_scope_id}\n{}", owner_key.trim())
}

pub(super) fn watcher_id_from_origin(origin: Option<&str>) -> Option<String> {
    let raw = origin?.trim();
    let rest = raw.strip_prefix("watcher:")?.trim();
    (!rest.is_empty()).then(|| rest.to_owned())
}

pub(super) fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339()
}

pub(super) static FALLBACK_TURN_COUNTER: AtomicU64 = AtomicU64::new(0);

pub(super) fn fallback_turn_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let counter = FALLBACK_TURN_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("trn_{nanos:032x}{counter:04x}")
}

pub(super) struct QueuedTurn {
    pub(super) info: TurnInfo,
    pub(super) cancel: CancelToken,
    pub(super) waiter: oneshot::Sender<Result<TurnLease, TurnCancelReason>>,
}

pub(super) struct ActiveTurn {
    pub(super) info: TurnInfo,
    pub(super) cancel: CancelToken,
}

#[derive(Default)]
pub(super) struct ControllerState {
    pub(super) active: HashMap<String, ActiveTurn>,
    pub(super) queue: HashMap<String, VecDeque<QueuedTurn>>,
}

pub(super) enum HumanStart {
    Ready(TurnLease),
    Wait(oneshot::Receiver<Result<TurnLease, TurnCancelReason>>),
}

/// Owns active and queued turns for every conversation in this server process.
pub struct TurnController {
    pub(super) state: Mutex<ControllerState>,
    pub(super) store: Option<Arc<Store>>,
}

impl TurnController {
    /// Re-activates one suspended turn under its original id and conversation.
    pub fn resume_suspended(self: &Arc<Self>, turn: &TurnRecord) -> Option<TurnLease> {
        let key = conversation_key(&turn.project_scope_id, &turn.owner_key);
        let mut state = self.lock();
        if state.active.contains_key(&key) {
            return None;
        }
        let mut info = TurnInfo::from(turn.clone());
        info.status = "running".to_owned();
        info.started_at = Some(now_rfc3339());
        let cancel = CancelToken::new();
        state.active.insert(
            key,
            ActiveTurn {
                info: info.clone(),
                cancel: cancel.clone(),
            },
        );
        drop(state);
        self.set_store_status(&info.id, "running", None);
        Some(self.make_lease(self, info, cancel))
    }
}
