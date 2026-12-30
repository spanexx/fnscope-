use fnscope_agent::CancelToken;
use fnscope_store::{Store, TurnRecord};
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::oneshot;

use super::core::*;
use super::lease::TurnLease;
use super::runtime::*;

impl TurnController {
    /// Builds a controller and parks stale turns as suspended for explicit recovery.
    pub fn new(store: Option<Arc<Store>>) -> Self {
        if let Some(store) = store.as_ref() {
            let _ = store.suspend_dangling_turns();
        }
        Self {
            state: Mutex::new(ControllerState::default()),
            store,
        }
    }

    pub(super) fn lock(&self) -> std::sync::MutexGuard<'_, ControllerState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(super) fn new_turn(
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
                let _ = store.append_durability_journal(
                    project_scope_id,
                    None,
                    &row.id,
                    if status == "running" {
                        "started"
                    } else {
                        "queued"
                    },
                    status,
                    &serde_json::json!({
                        "origin": origin,
                        "ownerKind": owner_kind.as_str(),
                        "ownerKey": owner_key.trim(),
                    }),
                );
                return TurnInfo::from(row);
            }
        }
        let now = now_rfc3339();
        let (queue_policy, interrupt_policy) = match owner_kind {
            OwnerKind::Human => ("preempt_watchers", "human_priority"),
            OwnerKind::Watcher => ("queue", "preemptible"),
            OwnerKind::Subagent => ("queue", "parent_cancel"),
            OwnerKind::System => ("queue", "cancelled_on_restart"),
        };
        TurnInfo {
            id: fallback_turn_id(),
            project_scope_id: project_scope_id.to_owned(),
            owner_key: owner_key.trim().to_owned(),
            origin: origin.map(str::to_owned),
            owner_kind: owner_kind.as_str().to_owned(),
            status: status.to_owned(),
            queue_policy: queue_policy.to_owned(),
            interrupt_policy: interrupt_policy.to_owned(),
            queued_at: now.clone(),
            started_at: (status == "running").then_some(now),
        }
    }

    pub(super) fn set_store_status(&self, id: &str, status: &str, error: Option<&str>) {
        if let Some(store) = self.store.as_ref() {
            let _ = store.update_turn_status(id, status, error);
            let row = store.get_turn(id).ok().flatten();
            let project = row
                .as_ref()
                .map(|turn| turn.project_scope_id.as_str())
                .unwrap_or("");
            let session = row
                .as_ref()
                .and_then(|turn| turn.assistant_session_id.as_deref());
            let _ = store.append_durability_journal(
                project,
                session,
                id,
                "status",
                status,
                &serde_json::json!({ "error": error }),
            );
        }
    }

    pub(super) fn make_lease(
        &self,
        lane: &Arc<Self>,
        info: TurnInfo,
        cancel: CancelToken,
    ) -> TurnLease {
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
                        queue_policy: "preempt_watchers".to_owned(),
                        interrupt_policy: "human_priority".to_owned(),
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

    pub(super) fn release(self: &Arc<Self>, info: &TurnInfo, status: &str, error: Option<&str>) {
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
