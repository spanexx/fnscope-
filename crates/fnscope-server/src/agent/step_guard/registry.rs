//! Process-wide registry of turns paused at a step-limit boundary.
//!
//! One responsibility: arm a cancel-aware wait slot for ask-user decisions and
//! let the Continue route signal exactly one pending turn. Keys include project
//! root, assistant session, execution scope and turn, so concurrent projects or
//! sessions cannot resume each other. Slots are removed on signal, timeout,
//! cancellation, timeout disposal and watcher drop, so the map cannot leak.

use fnscope_agent::CancelToken;
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Identity of one paused step-limit wait.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitKey {
    /// Canonical project root (same key the scope registry uses).
    pub project_key: String,
    /// Owning assistant session id.
    pub session_id: String,
    /// Execution scope id, e.g. `s2`.
    pub scope_id: String,
    /// Durable turn id, when the scope belongs to one.
    pub turn_id: Option<String>,
}

impl WaitKey {
    /// Stable map key with newline separators that cannot collide across fields.
    pub fn map_key(&self) -> String {
        format!(
            "{}\n{}\n{}\n{}",
            self.project_key,
            self.session_id,
            self.scope_id,
            self.turn_id.as_deref().unwrap_or("")
        )
    }
}

/// Why a waiter stopped waiting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitOutcome {
    /// The user clicked Continue.
    Continued,
    /// The turn's cancel token fired while paused.
    Cancelled,
    /// The bounded wait expired before the user clicked.
    TimedOut,
    /// A newer wait replaced this one or the slot was closed.
    Closed,
}

struct WaitState {
    signalled: bool,
    closed: bool,
}

/// One armed wait slot; cheap to share between route and controller thread.
pub struct WaitSlot {
    project_key: String,
    session_id: String,
    scope_id: String,
    turn_id: Option<String>,
    state: Mutex<WaitState>,
    notify: Condvar,
}

impl WaitSlot {
    fn new(key: &WaitKey) -> Self {
        Self {
            project_key: key.project_key.clone(),
            session_id: key.session_id.clone(),
            scope_id: key.scope_id.clone(),
            turn_id: key.turn_id.clone(),
            state: Mutex::new(WaitState {
                signalled: false,
                closed: false,
            }),
            notify: Condvar::new(),
        }
    }

    /// True when this slot belongs to the requested scope identity.
    fn matches(
        &self,
        project_key: &str,
        session_id: Option<&str>,
        scope_id: Option<&str>,
        turn_id: Option<&str>,
    ) -> bool {
        self.project_key == project_key
            && session_id.is_none_or(|value| self.session_id == value)
            && scope_id.is_none_or(|value| self.scope_id == value)
            && turn_id.is_none_or(|value| self.turn_id.as_deref() == Some(value))
    }

    fn signal(&self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.signalled = true;
        self.notify.notify_all();
    }

    fn close(&self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.closed = true;
        self.notify.notify_all();
    }

    /// Blocks until signalled, cancelled, closed or `timeout` expires.
    pub fn wait(&self, cancel: &CancelToken, timeout: Duration) -> WaitOutcome {
        let deadline = Instant::now() + timeout;
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        loop {
            if state.signalled {
                return WaitOutcome::Continued;
            }
            if state.closed {
                return WaitOutcome::Closed;
            }
            if cancel.is_cancelled() {
                return WaitOutcome::Cancelled;
            }
            let now = Instant::now();
            if now >= deadline {
                return WaitOutcome::TimedOut;
            }
            let slice = (deadline - now).min(Duration::from_millis(50));
            let (next, _) = self
                .notify
                .wait_timeout(state, slice)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state = next;
        }
    }
}

/// Metadata returned after a Continue route woke one waiter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignalledWait {
    pub scope_id: String,
    pub turn_id: Option<String>,
}

/// Map of pending waits keyed by [`WaitKey::map_key`].
#[derive(Default)]
pub struct StepLimitRegistry {
    waits: Mutex<HashMap<String, Arc<WaitSlot>>>,
}

impl StepLimitRegistry {
    /// Builds an empty registry (tests construct their own isolated instance).
    pub fn new() -> Self {
        Self::default()
    }

    /// Shared process-wide registry used by the server and the Continue route.
    pub fn global() -> Arc<Self> {
        static GLOBAL: OnceLock<Arc<StepLimitRegistry>> = OnceLock::new();
        Arc::clone(GLOBAL.get_or_init(|| Arc::new(Self::new())))
    }

    /// Arms one wait slot, closing any displaced slot with the same key.
    pub fn arm(&self, key: &WaitKey) -> Arc<WaitSlot> {
        let slot = Arc::new(WaitSlot::new(key));
        let mut waits = self.lock();
        if let Some(previous) = waits.insert(key.map_key(), Arc::clone(&slot)) {
            previous.close();
        }
        slot
    }

    /// Removes a slot only when it is still the same instance.
    pub fn disarm(&self, key: &str, slot: &Arc<WaitSlot>) {
        let mut waits = self.lock();
        if waits
            .get(key)
            .is_some_and(|current| Arc::ptr_eq(current, slot))
        {
            waits.remove(key);
        }
    }

    /// Signals one pending wait matching the scope identity; None means no waiter.
    pub fn signal_matching(
        &self,
        project_key: &str,
        session_id: Option<&str>,
        scope_id: Option<&str>,
        turn_id: Option<&str>,
    ) -> Option<SignalledWait> {
        let mut waits = self.lock();
        let key = waits
            .iter()
            .find(|(_, slot)| slot.matches(project_key, session_id, scope_id, turn_id))
            .map(|(key, _)| key.clone())?;
        let slot = waits.remove(&key)?;
        drop(waits);
        slot.signal();
        Some(SignalledWait {
            scope_id: slot.scope_id.clone(),
            turn_id: slot.turn_id.clone(),
        })
    }

    /// Number of currently armed waits; tests use it to prove cleanup.
    pub fn pending_len(&self) -> usize {
        self.lock().len()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<WaitSlot>>> {
        self.waits
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}
