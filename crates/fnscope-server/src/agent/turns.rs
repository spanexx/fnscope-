//! Server-owned assistant turns: one active turn per conversation and a FIFO queue.
//!
//! The controller is the single owner of conversation execution. Human requests
//! preempt watcher auto-continue turns; watcher auto-continue prompts queue behind
//! a busy conversation and are revalidated by the caller after they win a slot.
//! Every turn carries a stable `trn_<hex>` id that is persisted and streamed.

use fnscope_agent::CancelToken;
use fnscope_store::{Store, TurnRecord};
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::oneshot;

/// Who requested a turn; drives busy-queue policy and stop notice wording.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnerKind {
    /// Human action in the UI or API.
    Human,
    /// Automatic or human-triggered watcher work.
    Watcher,
    /// Reserved for background/system turns.
    System,
}

impl OwnerKind {
    /// Stable store value for the turn row.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Watcher => "watcher",
            Self::System => "system",
        }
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
    pub queued_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
}

impl From<TurnRecord> for TurnInfo {
    fn from(row: TurnRecord) -> Self {
        Self {
            id: row.id,
            project_scope_id: row.project_scope_id,
            owner_key: row.owner_key,
            origin: row.origin,
            owner_kind: row.owner_kind,
            status: row.status,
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

fn watcher_id_from_origin(origin: Option<&str>) -> Option<String> {
    let raw = origin?.trim();
    let rest = raw.strip_prefix("watcher:")?.trim();
    (!rest.is_empty()).then(|| rest.to_owned())
}

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339()
}

static FALLBACK_TURN_COUNTER: AtomicU64 = AtomicU64::new(0);

fn fallback_turn_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let counter = FALLBACK_TURN_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("trn_{nanos:032x}{counter:04x}")
}

struct QueuedTurn {
    info: TurnInfo,
    cancel: CancelToken,
    waiter: oneshot::Sender<Result<TurnLease, TurnCancelReason>>,
}

struct ActiveTurn {
    info: TurnInfo,
    cancel: CancelToken,
}

#[derive(Default)]
struct ControllerState {
    active: HashMap<String, ActiveTurn>,
    queue: HashMap<String, VecDeque<QueuedTurn>>,
}

enum HumanStart {
    Ready(TurnLease),
    Wait(oneshot::Receiver<Result<TurnLease, TurnCancelReason>>),
}

/// Owns active and queued turns for every conversation in this server process.
pub struct TurnController {
    state: Mutex<ControllerState>,
    store: Option<Arc<Store>>,
}

impl TurnController {
    /// Builds a controller, marking stale turns from a previous process interrupted.
    pub fn new(store: Option<Arc<Store>>) -> Self {
        if let Some(store) = store.as_ref() {
            let _ = store.interrupt_dangling_turns();
        }
        Self {
            state: Mutex::new(ControllerState::default()),
            store,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ControllerState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn new_turn(
        &self,
        project_scope_id: &str,
        owner_key: &str,
        origin: Option<&str>,
        owner_kind: OwnerKind,
        status: &str,
    ) -> TurnInfo {
        if let Some(store) = self.store.as_ref() {
            if let Ok(row) = store.create_turn(
                project_scope_id,
                owner_key,
                origin,
                owner_kind.as_str(),
                status,
            ) {
                return TurnInfo::from(row);
            }
        }
        let now = now_rfc3339();
        TurnInfo {
            id: fallback_turn_id(),
            project_scope_id: project_scope_id.to_owned(),
            owner_key: owner_key.trim().to_owned(),
            origin: origin.map(str::to_owned),
            owner_kind: owner_kind.as_str().to_owned(),
            status: status.to_owned(),
            queued_at: now.clone(),
            started_at: (status == "running").then_some(now),
        }
    }

    fn set_store_status(&self, id: &str, status: &str, error: Option<&str>) {
        if let Some(store) = self.store.as_ref() {
            let _ = store.update_turn_status(id, status, error);
        }
    }

    fn make_lease(&self, lane: &Arc<Self>, info: TurnInfo, cancel: CancelToken) -> TurnLease {
        TurnLease {
            controller: Arc::clone(lane),
            info,
            cancel,
            bound_scope: Mutex::new(None),
            outcome: Mutex::new(None),
        }
    }

    /// Starts a human turn immediately, or waits behind an already-cancelled watcher.
    pub async fn start_human(
        self: &Arc<Self>,
        project_scope_id: &str,
        owner_key: &str,
        origin: Option<&str>,
    ) -> Result<TurnLease, TurnBusy> {
        let key = conversation_key(project_scope_id, owner_key);
        let outcome = {
            let mut state = self.lock();
            if let Some(active) = state.active.get(&key) {
                if active.info.owner_kind == OwnerKind::Human.as_str() {
                    return Err(TurnBusy {
                        active: active.info.clone(),
                    });
                }
                // The watcher turn is winding down after cancellation. Put the
                // human at the front so it starts as soon as the lease releases.
                active.cancel.cancel();
                let info = self.new_turn(
                    project_scope_id,
                    owner_key,
                    origin,
                    OwnerKind::Human,
                    "queued",
                );
                let cancel = CancelToken::new();
                let (tx, rx) = oneshot::channel();
                state.queue.entry(key).or_default().push_front(QueuedTurn {
                    info,
                    cancel,
                    waiter: tx,
                });
                HumanStart::Wait(rx)
            } else {
                let info = self.new_turn(
                    project_scope_id,
                    owner_key,
                    origin,
                    OwnerKind::Human,
                    "running",
                );
                let cancel = CancelToken::new();
                state.active.insert(
                    key,
                    ActiveTurn {
                        info: info.clone(),
                        cancel: cancel.clone(),
                    },
                );
                HumanStart::Ready(self.make_lease(self, info, cancel))
            }
        };
        match outcome {
            HumanStart::Ready(lease) => Ok(lease),
            HumanStart::Wait(rx) => match rx.await {
                Ok(Ok(lease)) => Ok(lease),
                _ => Err(TurnBusy {
                    active: TurnInfo {
                        id: String::new(),
                        project_scope_id: project_scope_id.to_owned(),
                        owner_key: owner_key.to_owned(),
                        origin: origin.map(str::to_owned),
                        owner_kind: OwnerKind::Human.as_str().to_owned(),
                        status: "cancelled".to_owned(),
                        queued_at: now_rfc3339(),
                        started_at: None,
                    },
                }),
            },
        }
    }

    /// Waits for a turn slot in one conversation, queueing if another turn is active.
    pub async fn acquire_queued(
        self: &Arc<Self>,
        project_scope_id: &str,
        owner_key: &str,
        origin: Option<&str>,
        owner_kind: OwnerKind,
    ) -> Result<TurnLease, TurnCancelReason> {
        let key = conversation_key(project_scope_id, owner_key);
        let rx = {
            let mut state = self.lock();
            if !state.active.contains_key(&key) {
                let info =
                    self.new_turn(project_scope_id, owner_key, origin, owner_kind, "running");
                let cancel = CancelToken::new();
                state.active.insert(
                    key,
                    ActiveTurn {
                        info: info.clone(),
                        cancel: cancel.clone(),
                    },
                );
                return Ok(self.make_lease(self, info, cancel));
            }
            let info = self.new_turn(project_scope_id, owner_key, origin, owner_kind, "queued");
            let cancel = CancelToken::new();
            let (tx, rx) = oneshot::channel();
            state.queue.entry(key).or_default().push_back(QueuedTurn {
                info,
                cancel,
                waiter: tx,
            });
            rx
        };
        rx.await.unwrap_or(Err(TurnCancelReason::Project))
    }

    /// Cancels the active watcher turn and drops queued watcher auto-continues
    /// for one main conversation. Returns the displaced watcher ids so the
    /// caller can record `human` stop notices.
    pub fn preempt_watchers(&self, project_scope_id: &str, owner_key: &str) -> Vec<String> {
        let key = conversation_key(project_scope_id, owner_key);
        let mut displaced = Vec::new();
        let mut store_updates = Vec::new();
        let waiters = {
            let mut state = self.lock();
            if let Some(active) = state.active.get(&key) {
                if active.info.owner_kind == OwnerKind::Watcher.as_str() {
                    active.cancel.cancel();
                    if let Some(watcher_id) = watcher_id_from_origin(active.info.origin.as_deref())
                    {
                        displaced.push(watcher_id);
                    }
                }
            }
            let mut removed = Vec::new();
            if let Some(queue) = state.queue.get_mut(&key) {
                let mut keep = VecDeque::new();
                while let Some(item) = queue.pop_front() {
                    if item.info.owner_kind == OwnerKind::Watcher.as_str() {
                        if let Some(watcher_id) =
                            watcher_id_from_origin(item.info.origin.as_deref())
                        {
                            displaced.push(watcher_id);
                        }
                        store_updates.push(item.info.id.clone());
                        removed.push(item);
                    } else {
                        keep.push_back(item);
                    }
                }
                *queue = keep;
            }
            removed
        };
        for id in store_updates {
            self.set_store_status(
                &id,
                "cancelled",
                Some("human turn preempted watcher auto-continue"),
            );
        }
        for item in waiters {
            let _ = item.waiter.send(Err(TurnCancelReason::Human));
        }
        displaced
    }

    /// Cancels one active token or removes one queued turn by id.
    pub fn cancel_turn(&self, turn_id: &str) -> bool {
        let queued = {
            let mut state = self.lock();
            let active = state
                .active
                .values()
                .find(|active| active.info.id == turn_id);
            if let Some(active) = active {
                active.cancel.cancel();
                return true;
            }
            let mut found_key = None;
            let mut found_index = None;
            for (key, queue) in state.queue.iter() {
                if let Some(index) = queue.iter().position(|item| item.info.id == turn_id) {
                    found_key = Some(key.clone());
                    found_index = Some(index);
                    break;
                }
            }
            if let (Some(key), Some(index)) = (found_key, found_index) {
                state
                    .queue
                    .get_mut(&key)
                    .and_then(|queue| queue.remove(index))
            } else {
                None
            }
        };
        if let Some(item) = queued {
            self.set_store_status(&item.info.id, "cancelled", Some("cancelled by user"));
            let _ = item.waiter.send(Err(TurnCancelReason::User));
            return true;
        }
        false
    }

    /// Cancels every active and queued turn in one project; returns active count.
    pub fn cancel_project(&self, project_scope_id: &str) -> usize {
        let mut active_count = 0;
        let mut queued = Vec::new();
        {
            let mut state = self.lock();
            for active in state.active.values() {
                if active.info.project_scope_id == project_scope_id {
                    active.cancel.cancel();
                    active_count += 1;
                }
            }
            for queue in state.queue.values_mut() {
                let mut keep = VecDeque::new();
                while let Some(item) = queue.pop_front() {
                    if item.info.project_scope_id == project_scope_id {
                        queued.push(item);
                    } else {
                        keep.push_back(item);
                    }
                }
                *queue = keep;
            }
        }
        for item in queued {
            self.set_store_status(&item.info.id, "cancelled", Some("project cancelled"));
            let _ = item.waiter.send(Err(TurnCancelReason::Project));
        }
        active_count
    }

    /// Snapshot of one conversation's active and queued turns.
    pub fn status(&self, project_scope_id: &str, owner_key: &str) -> ConversationStatus {
        let key = conversation_key(project_scope_id, owner_key);
        let state = self.lock();
        ConversationStatus {
            active_turn: state.active.get(&key).map(|active| active.info.clone()),
            queued: state
                .queue
                .get(&key)
                .map(|queue| queue.iter().map(|item| item.info.clone()).collect())
                .unwrap_or_default(),
        }
    }

    /// True when a turn id belongs to the named project.
    pub fn turn_belongs_to_project(&self, turn_id: &str, project_scope_id: &str) -> bool {
        if let Some(store) = self.store.as_ref() {
            if let Ok(Some(row)) = store.get_turn(turn_id) {
                return row.project_scope_id == project_scope_id;
            }
        }
        let state = self.lock();
        state.active.values().any(|active| {
            active.info.id == turn_id && active.info.project_scope_id == project_scope_id
        }) || state
            .queue
            .values()
            .flatten()
            .any(|item| item.info.id == turn_id && item.info.project_scope_id == project_scope_id)
    }

    fn release(self: &Arc<Self>, info: &TurnInfo, status: &str, error: Option<&str>) {
        let key = conversation_key(&info.project_scope_id, &info.owner_key);
        let next = {
            let mut state = self.lock();
            if state
                .active
                .get(&key)
                .is_some_and(|active| active.info.id == info.id)
            {
                state.active.remove(&key);
            }
            let queued = state
                .queue
                .get_mut(&key)
                .and_then(|queue| queue.pop_front());
            if let Some(item) = queued {
                let now = now_rfc3339();
                let mut next_info = item.info;
                next_info.status = "running".to_owned();
                next_info.started_at = Some(now);
                state.active.insert(
                    key.clone(),
                    ActiveTurn {
                        info: next_info.clone(),
                        cancel: item.cancel.clone(),
                    },
                );
                Some((next_info, item.cancel, item.waiter))
            } else {
                state.queue.remove(&key);
                None
            }
        };
        self.set_store_status(&info.id, status, error);
        if let Some((next_info, next_cancel, waiter)) = next {
            self.set_store_status(&next_info.id, "running", None);
            let lease = self.make_lease(self, next_info, next_cancel);
            let _ = waiter.send(Ok(lease));
        }
    }
}

/// Held for a turn's lifetime; releasing activates the next queued turn.
pub struct TurnLease {
    controller: Arc<TurnController>,
    info: TurnInfo,
    cancel: CancelToken,
    bound_scope: Mutex<Option<(String, String)>>,
    outcome: Mutex<Option<(String, Option<String>)>>,
}

impl TurnLease {
    /// Unique durable turn id (`trn_<hex>`).
    pub fn id(&self) -> &str {
        &self.info.id
    }

    /// Conversation metadata for this turn.
    pub fn info(&self) -> &TurnInfo {
        &self.info
    }

    /// Origin stamp carried from the request (`watcher:<id>` or `None`).
    pub fn origin(&self) -> Option<&str> {
        self.info.origin.as_deref()
    }

    /// Cooperative stop flag shared with the engine run registry.
    pub fn cancel_token(&self) -> CancelToken {
        self.cancel.clone()
    }

    /// Binds the turn to its archived conversation messages and scope, and tags
    /// live stream frames for that scope with this turn id.
    pub fn bind(&self, assistant_session_id: &str, user_seq: i64, assistant_seq: i64) {
        let scope_id = format!("s{assistant_seq}");
        if let Some(store) = self.controller.store.as_ref() {
            let _ = store.bind_turn(
                &self.info.id,
                assistant_session_id,
                user_seq,
                assistant_seq,
                &scope_id,
            );
        }
        crate::agent::stream::bind_scope_turn(assistant_session_id, &scope_id, &self.info.id);
        if let Ok(mut bound) = self.bound_scope.lock() {
            *bound = Some((assistant_session_id.to_owned(), scope_id));
        }
    }

    /// Records the terminal status used when the lease releases.
    pub fn finish(&self, status: &str, error: Option<&str>) {
        if let Ok(mut outcome) = self.outcome.lock() {
            *outcome = Some((status.to_owned(), error.map(str::to_owned)));
        }
    }
}

impl Drop for TurnLease {
    fn drop(&mut self) {
        let (status, error) = self
            .outcome
            .lock()
            .ok()
            .and_then(|outcome| outcome.clone())
            .unwrap_or_else(|| ("interrupted".to_owned(), None));
        if let Ok(bound) = self.bound_scope.lock() {
            if let Some((session_id, scope_id)) = bound.as_ref() {
                crate::agent::stream::unbind_scope_turn(session_id, scope_id);
            }
        }
        self.controller
            .release(&self.info, &status, error.as_deref());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn one_active_turn_per_conversation_and_fifo_queue() {
        let controller = Arc::new(TurnController::new(None));
        let first = controller
            .acquire_queued("/project", "main", Some("watcher:a"), OwnerKind::Watcher)
            .await
            .expect("first turn");
        assert_eq!(first.info().status, "running");
        let controller_clone = Arc::clone(&controller);
        let queued_a = tokio::spawn({
            let controller = Arc::clone(&controller_clone);
            async move {
                controller
                    .acquire_queued("/project", "main", Some("watcher:b"), OwnerKind::Watcher)
                    .await
            }
        });
        tokio::task::yield_now().await;
        let queue_second = {
            let controller = Arc::clone(&controller_clone);
            async move {
                controller
                    .acquire_queued("/project", "main", Some("watcher:c"), OwnerKind::Watcher)
                    .await
            }
        };
        let queued_c = tokio::spawn(queue_second);
        tokio::task::yield_now().await;
        let status = controller.status("/project", "main");
        assert_eq!(
            status
                .active_turn
                .as_ref()
                .map(|turn| turn.origin.as_deref()),
            Some(Some("watcher:a"))
        );
        assert_eq!(status.queued.len(), 2);

        first.finish("completed", None);
        drop(first);
        let second = queued_a.await.expect("join").expect("second turn");
        assert_eq!(second.origin(), Some("watcher:b"));
        second.finish("completed", None);
        drop(second);
        let third = queued_c.await.expect("join").expect("third turn");
        assert_eq!(third.origin(), Some("watcher:c"));
        third.finish("completed", None);
        drop(third);
        assert!(controller.status("/project", "main").active_turn.is_none());
    }

    #[tokio::test]
    async fn human_preempts_watcher_and_rejects_human_human() {
        let controller = Arc::new(TurnController::new(None));
        let watcher = controller
            .acquire_queued("/project", "main", Some("watcher:a"), OwnerKind::Watcher)
            .await
            .expect("watcher turn");
        let controller_clone = Arc::clone(&controller);
        let queued = tokio::spawn({
            let controller = Arc::clone(&controller_clone);
            async move {
                controller
                    .acquire_queued("/project", "main", Some("watcher:b"), OwnerKind::Watcher)
                    .await
            }
        });
        tokio::task::yield_now().await;
        let displaced = controller.preempt_watchers("/project", "main");
        assert_eq!(displaced, vec!["a".to_owned(), "b".to_owned()]);
        assert!(watcher.cancel_token().is_cancelled());
        match queued.await.expect("join") {
            Err(TurnCancelReason::Human) => {}
            _ => panic!("queued watcher should be cancelled by the human takeover"),
        }
        let controller_clone = Arc::clone(&controller);
        let human_wait = tokio::spawn({
            let controller = Arc::clone(&controller_clone);
            async move { controller.start_human("/project", "main", None).await }
        });
        tokio::task::yield_now().await;
        assert!(
            !human_wait.is_finished(),
            "human waits for cancelled watcher lease"
        );
        watcher.finish("interrupted", None);
        drop(watcher);
        let human = human_wait.await.expect("join").expect("human turn");
        let busy = controller
            .start_human("/project", "main", None)
            .await
            .err()
            .expect("second human is busy");
        assert_eq!(busy.active.id, human.id());
        human.finish("completed", None);
        drop(human);
    }

    #[tokio::test]
    async fn independent_conversations_and_turn_cancel() {
        let controller = Arc::new(TurnController::new(None));
        let watcher_a = controller
            .acquire_queued(
                "/project",
                "watcher:a",
                Some("watcher:a"),
                OwnerKind::Watcher,
            )
            .await
            .expect("watcher a");
        let watcher_b = controller
            .acquire_queued(
                "/project",
                "watcher:b",
                Some("watcher:b"),
                OwnerKind::Watcher,
            )
            .await
            .expect("watcher b");
        assert_ne!(watcher_a.id(), watcher_b.id());
        assert!(controller.cancel_turn(watcher_a.id()));
        assert!(watcher_a.cancel_token().is_cancelled());
        assert!(!watcher_b.cancel_token().is_cancelled());
        assert!(!controller.cancel_turn("trn_missing"));
        watcher_a.finish("interrupted", None);
        watcher_b.finish("completed", None);
        drop(watcher_a);
        drop(watcher_b);
    }

    #[tokio::test]
    async fn queued_turn_can_be_cancelled_before_it_starts() {
        let controller = Arc::new(TurnController::new(None));
        let active = controller
            .acquire_queued("/project", "main", None, OwnerKind::Human)
            .await
            .expect("active");
        let controller_clone = Arc::clone(&controller);
        let queued = tokio::spawn({
            let controller = Arc::clone(&controller_clone);
            async move {
                controller
                    .acquire_queued("/project", "main", Some("watcher:a"), OwnerKind::Watcher)
                    .await
            }
        });
        tokio::task::yield_now().await;
        let status = controller.status("/project", "main");
        let queued_id = status.queued[0].id.clone();
        assert!(controller.cancel_turn(&queued_id));
        match queued.await.expect("join") {
            Err(TurnCancelReason::User) => {}
            _ => panic!("queued turn should be cancelled by the user cancel route"),
        }
        active.finish("completed", None);
        drop(active);
        assert!(controller.status("/project", "main").active_turn.is_none());
    }
}
