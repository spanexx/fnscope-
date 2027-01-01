//! Keyed sidecar pool with RAII leases, generation fencing and idle timers.
//!
//! The pool owns the sidecar map and lease counts. Timer callbacks re-lock the
//! pool, verify the generation, idle epoch, lease count and due time, and only
//! then remove and shut the sidecar down while the lock still prevents a
//! replacement from reusing its temp directory.

use super::timer::{SystemClock, ThreadTimerScheduler};
use super::{
    idle_reap_decision, IdleDecision, IdleObservation, IdleShutdownPolicy, IdleSidecar,
    SidecarClock, TimerScheduler, TimerToken,
};
use std::collections::HashMap;
use std::ops::Deref;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

struct Entry<S: IdleSidecar> {
    sidecar: Arc<S>,
    generation: u64,
    active_leases: usize,
    last_used_ms: u64,
    idle_epoch: u64,
    timer: Option<Box<dyn TimerToken>>,
}

struct PoolState<S: IdleSidecar> {
    entries: HashMap<String, Entry<S>>,
    next_generation: u64,
}

struct PoolInner<S: IdleSidecar> {
    policy: IdleShutdownPolicy,
    clock: Arc<dyn SidecarClock>,
    scheduler: Box<dyn TimerScheduler>,
    state: Mutex<PoolState<S>>,
}

impl<S: IdleSidecar> PoolInner<S> {
    fn lock(&self) -> MutexGuard<'_, PoolState<S>> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl<S: IdleSidecar> Drop for PoolInner<S> {
    fn drop(&mut self) {
        let (entries, tokens) = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let mut entries = Vec::with_capacity(state.entries.len());
            let mut tokens: Vec<Box<dyn TimerToken>> = Vec::new();
            for (_, mut entry) in state.entries.drain() {
                entry.idle_epoch = entry.idle_epoch.wrapping_add(1);
                if let Some(token) = entry.timer.take() {
                    token.cancel();
                    tokens.push(token);
                }
                entries.push(entry);
            }
            (entries, tokens)
        };
        cancel_and_wait(tokens);
        for entry in &entries {
            entry.sidecar.shutdown_idle();
        }
    }
}

fn cancel_and_wait(tokens: Vec<Box<dyn TimerToken>>) {
    for token in &tokens {
        token.cancel();
    }
    for token in tokens {
        token.wait_finished();
    }
}

/// Active-use lease for one pooled sidecar; dropping it starts the idle timer.
pub(crate) struct SidecarLease<S: IdleSidecar> {
    inner: Arc<PoolInner<S>>,
    key: String,
    generation: u64,
    sidecar: Arc<S>,
    reused: bool,
}

impl<S: IdleSidecar> SidecarLease<S> {
    /// True when this lease reused an existing sidecar instead of spawning one.
    pub(crate) fn reused(&self) -> bool {
        self.reused
    }
}

impl<S: IdleSidecar> Deref for SidecarLease<S> {
    type Target = S;

    fn deref(&self) -> &Self::Target {
        &self.sidecar
    }
}

impl<S: IdleSidecar> Drop for SidecarLease<S> {
    fn drop(&mut self) {
        let now = self.inner.clock.now_ms();
        let mut retired: Vec<Box<dyn TimerToken>> = Vec::new();
        {
            let mut state = self.inner.lock();
            let Some(entry) = state.entries.get_mut(&self.key) else {
                return;
            };
            if entry.generation != self.generation || !Arc::ptr_eq(&entry.sidecar, &self.sidecar) {
                return;
            }
            entry.active_leases = entry.active_leases.saturating_sub(1);
            entry.last_used_ms = now;
            entry.idle_epoch = entry.idle_epoch.wrapping_add(1);
            if let Some(token) = entry.timer.take() {
                token.cancel();
                retired.push(token);
            }
            if entry.active_leases == 0 {
                if let Some(timeout) = self.inner.policy.timeout() {
                    let generation = entry.generation;
                    let epoch = entry.idle_epoch;
                    let key = self.key.clone();
                    let weak: Weak<PoolInner<S>> = Arc::downgrade(&self.inner);
                    let token = self.inner.scheduler.schedule(
                        timeout,
                        Box::new(move || reap_if_due(&weak, &key, generation, epoch)),
                    );
                    entry.timer = Some(token);
                }
            }
        }
        cancel_and_wait(retired);
    }
}

/// Keyed sidecar pool with lazy spawn and idle shutdown.
pub(crate) struct SidecarPool<S: IdleSidecar> {
    inner: Arc<PoolInner<S>>,
}

impl<S: IdleSidecar> SidecarPool<S> {
    /// Builds the production pool using the environment idle policy.
    pub(crate) fn from_env() -> Self {
        Self::with_policy(IdleShutdownPolicy::from_env())
    }

    /// Builds a production pool with an explicit policy.
    pub(crate) fn with_policy(policy: IdleShutdownPolicy) -> Self {
        Self::with_parts(
            policy,
            Arc::new(SystemClock::new()),
            Box::new(ThreadTimerScheduler),
        )
    }

    /// Builds a pool with no idle shutdown.
    pub(crate) fn disabled() -> Self {
        Self::with_policy(IdleShutdownPolicy::disabled())
    }

    /// Builds a pool with injected clock and scheduler so tests stay deterministic.
    pub(crate) fn with_parts(
        policy: IdleShutdownPolicy,
        clock: Arc<dyn SidecarClock>,
        scheduler: Box<dyn TimerScheduler>,
    ) -> Self {
        Self {
            inner: Arc::new(PoolInner {
                policy,
                clock,
                scheduler,
                state: Mutex::new(PoolState {
                    entries: HashMap::new(),
                    next_generation: 1,
                }),
            }),
        }
    }

    /// Returns a lease for a healthy matching sidecar or spawns a replacement under the lock.
    pub(crate) fn ensure<E>(
        &self,
        key: &str,
        accept: impl FnOnce(&S) -> bool,
        before_replace: impl FnOnce(&S),
        spawn: impl FnOnce() -> Result<S, E>,
    ) -> Result<SidecarLease<S>, E> {
        let mut retired: Vec<Box<dyn TimerToken>> = Vec::new();
        let result = self.ensure_locked(key, accept, before_replace, spawn, &mut retired);
        cancel_and_wait(retired);
        result
    }

    fn ensure_locked<E>(
        &self,
        key: &str,
        accept: impl FnOnce(&S) -> bool,
        before_replace: impl FnOnce(&S),
        spawn: impl FnOnce() -> Result<S, E>,
        retired: &mut Vec<Box<dyn TimerToken>>,
    ) -> Result<SidecarLease<S>, E> {
        let now = self.inner.clock.now_ms();
        let mut state = self.inner.lock();
        if let Some(entry) = state.entries.get_mut(key) {
            if accept(&entry.sidecar) {
                entry.active_leases += 1;
                entry.last_used_ms = now;
                entry.idle_epoch = entry.idle_epoch.wrapping_add(1);
                if let Some(token) = entry.timer.take() {
                    token.cancel();
                    retired.push(token);
                }
                return Ok(SidecarLease {
                    inner: Arc::clone(&self.inner),
                    key: key.to_owned(),
                    generation: entry.generation,
                    sidecar: Arc::clone(&entry.sidecar),
                    reused: true,
                });
            }
        }
        if let Some(mut entry) = state.entries.remove(key) {
            entry.idle_epoch = entry.idle_epoch.wrapping_add(1);
            if let Some(token) = entry.timer.take() {
                token.cancel();
                retired.push(token);
            }
            before_replace(&entry.sidecar);
            if entry.active_leases == 0 {
                entry.sidecar.shutdown_idle();
            } else {
                entry.sidecar.release_temp_ownership();
            }
            drop(entry);
        }
        let spawned = spawn()?;
        let generation = state.next_generation;
        state.next_generation = state.next_generation.wrapping_add(1).max(1);
        let sidecar = Arc::new(spawned);
        state.entries.insert(
            key.to_owned(),
            Entry {
                sidecar: Arc::clone(&sidecar),
                generation,
                active_leases: 1,
                last_used_ms: now,
                idle_epoch: 1,
                timer: None,
            },
        );
        Ok(SidecarLease {
            inner: Arc::clone(&self.inner),
            key: key.to_owned(),
            generation,
            sidecar,
            reused: false,
        })
    }

    /// Removes and shuts down one project scope and every watcher sidecar under it.
    pub(crate) fn remove_project(&self, project_scope_id: &str) -> bool {
        let watcher_prefix = format!("{project_scope_id}#watcher:");
        let mut retired: Vec<Box<dyn TimerToken>> = Vec::new();
        let removed = {
            let mut state = self.inner.lock();
            let keys: Vec<String> = state
                .entries
                .keys()
                .filter(|key| key.as_str() == project_scope_id || key.starts_with(&watcher_prefix))
                .cloned()
                .collect();
            let mut removed = false;
            for key in keys {
                if let Some(mut entry) = state.entries.remove(&key) {
                    removed = true;
                    entry.idle_epoch = entry.idle_epoch.wrapping_add(1);
                    if let Some(token) = entry.timer.take() {
                        token.cancel();
                        retired.push(token);
                    }
                    entry.sidecar.shutdown_idle();
                }
            }
            removed
        };
        cancel_and_wait(retired);
        removed
    }

    /// Stops every sidecar, cancels timers and joins timer threads (server shutdown).
    pub(crate) fn shutdown(&self) {
        let mut retired: Vec<Box<dyn TimerToken>> = Vec::new();
        let entries = {
            let mut state = self.inner.lock();
            let mut entries = Vec::with_capacity(state.entries.len());
            for (_, mut entry) in state.entries.drain() {
                entry.idle_epoch = entry.idle_epoch.wrapping_add(1);
                if let Some(token) = entry.timer.take() {
                    token.cancel();
                    retired.push(token);
                }
                entry.sidecar.shutdown_idle();
                entries.push(entry);
            }
            entries
        };
        cancel_and_wait(retired);
        drop(entries);
    }
}

fn reap_if_due<S: IdleSidecar>(weak: &Weak<PoolInner<S>>, key: &str, generation: u64, epoch: u64) {
    let Some(inner) = weak.upgrade() else {
        return;
    };
    {
        let mut state = inner.lock();
        let now = inner.clock.now_ms();
        let (decision, idle_for, still_current) = match state.entries.get(key) {
            Some(entry) => {
                let idle_for = Duration::from_millis(now.saturating_sub(entry.last_used_ms));
                let observation = IdleObservation {
                    timeout: inner.policy.timeout(),
                    idle_for,
                    active_leases: entry.active_leases,
                    scheduled_generation: generation,
                    current_generation: entry.generation,
                    scheduled_epoch: epoch,
                    current_epoch: entry.idle_epoch,
                };
                (
                    idle_reap_decision(&observation),
                    idle_for,
                    entry.generation == generation
                        && entry.idle_epoch == epoch
                        && entry.active_leases == 0,
                )
            }
            None => (IdleDecision::KeepWaiting, Duration::ZERO, false),
        };
        match decision {
            IdleDecision::Reap => {
                if let Some(entry) = state.entries.remove(key) {
                    entry.sidecar.shutdown_idle();
                }
            }
            IdleDecision::KeepWaiting => {
                if still_current {
                    let timeout = inner.policy.timeout();
                    if let Some(entry) = state.entries.get_mut(key) {
                        if let Some(token) = entry.timer.take() {
                            token.cancel();
                        }
                        if let Some(timeout) = timeout.filter(|timeout| idle_for < *timeout) {
                            let remaining = timeout.saturating_sub(idle_for);
                            let weak = Arc::downgrade(&inner);
                            let owned_key = key.to_owned();
                            let token = inner.scheduler.schedule(
                                remaining,
                                Box::new(move || reap_if_due(&weak, &owned_key, generation, epoch)),
                            );
                            entry.timer = Some(token);
                        }
                    }
                }
            }
        }
    }
}
