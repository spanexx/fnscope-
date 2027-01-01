//! In-memory watcher presence clock, auto-continue countdowns and stop notices.

use fnscope_store::WatcherProfile;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Upper bound on a configured auto-continue countdown, in seconds.
pub const MAX_COUNTDOWN_SECONDS: i64 = 3600;
/// Maximum time one countdown poll sleeps before rechecking presence.
pub const COUNTDOWN_POLL_MS: u64 = 250;

/// One pending auto-continue countdown as the browser renders it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CountdownView {
    /// Watcher that scheduled the countdown.
    pub watcher_id: String,
    /// `running` or `paused`.
    pub state: String,
    /// Whole seconds left, rounded up; frozen while paused.
    pub remaining_seconds: i64,
    /// Configured countdown duration.
    pub total_seconds: i64,
    /// Exact prompt that will be sent when the countdown expires.
    pub prompt: String,
}

/// Why a pending auto-continue stopped, shown so every stop wakes the human.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StopView {
    /// halt | activity | paused | cancelled | take_over | human | turn_limit |
    /// dispatch_failed | disabled | deduped | satisfied | stale | claim_lost |
    /// expired | superseded.
    pub reason: String,
    /// One-line human-readable explanation.
    pub message: String,
    /// RFC 3339 instant the stop was recorded.
    pub at: String,
}

/// Claim metadata carried by one coordinated countdown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CountdownClaim {
    /// Durable claim id in `watcher_claims`.
    pub claim_id: String,
    /// Fencing generation of the claim.
    pub generation: i64,
    /// Canonical intent key used for dedupe.
    pub intent_key: String,
    /// patch, goal-coverage, plan or freeform.
    pub kind: String,
    /// Target id (patch/area/plan or empty).
    pub target_id: String,
    /// Owning plan id.
    pub plan_id: String,
    /// Action hint.
    pub action: String,
    /// State fingerprint captured at proposal time.
    pub observed: String,
    /// Coalescing priority.
    pub priority: i32,
    /// Watcher that owns this claim.
    pub source_watcher_id: String,
}

/// A claimed countdown ready for revalidation and dispatch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadyClaim {
    /// Exact prompt scheduled by the owner.
    pub prompt: String,
    /// Durable claim metadata to fence and revalidate.
    pub claim: CountdownClaim,
}

/// Result of one countdown presence tick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CountdownPoll {
    /// The countdown was cancelled, replaced or already claimed.
    Gone,
    /// The countdown is frozen and waiting for the human.
    Paused,
    /// The countdown is still running; sleep up to this long before rechecking.
    Waiting(Duration),
    /// The countdown reached zero; the prompt is claimed exactly once.
    Ready(String),
    /// A coordinated claim reached zero and must be revalidated before dispatch.
    ReadyClaim(ReadyClaim),
}

struct PendingCountdown {
    token: u64,
    watcher_id: String,
    prompt: String,
    total_seconds: i64,
    deadline: Instant,
    remaining: Duration,
    paused: bool,
    presence_aware: bool,
    activity_seq: u64,
    claim: Option<CountdownClaim>,
}

impl PendingCountdown {
    fn view(&self) -> CountdownView {
        let remaining = if self.paused {
            self.remaining
        } else {
            self.deadline.saturating_duration_since(Instant::now())
        };
        CountdownView {
            watcher_id: self.watcher_id.clone(),
            state: if self.paused { "paused" } else { "running" }.to_owned(),
            remaining_seconds: remaining.as_secs_f64().ceil().max(0.0) as i64,
            total_seconds: self.total_seconds,
            prompt: self.prompt.clone(),
        }
    }
}

#[derive(Default)]
struct ProjectPresence {
    activity_seq: u64,
    token_seq: u64,
    pending: HashMap<String, PendingCountdown>,
    stops: HashMap<String, StopView>,
}

/// In-memory presence clock and pending auto-continue countdowns per project.
///
/// Countdowns are deliberately ephemeral: a server restart wakes the human
/// instead of replaying a stale automatic turn.
#[derive(Default)]
pub struct WatcherPresence {
    projects: Mutex<HashMap<String, ProjectPresence>>,
}

fn stop_now(reason: &str, message: String) -> StopView {
    StopView {
        reason: reason.to_owned(),
        message,
        at: chrono::Utc::now().to_rfc3339(),
    }
}

impl WatcherPresence {
    /// Creates an empty presence registry.
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, ProjectPresence>> {
        self.projects
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Schedules (or replaces) one watcher's countdown and returns its token.
    pub fn schedule(
        &self,
        project: &str,
        profile: &WatcherProfile,
        prompt: &str,
        seconds: i64,
    ) -> u64 {
        self.schedule_claim(project, profile, prompt, seconds, None)
    }

    /// Schedules (or replaces) one watcher countdown, optionally tied to a durable claim.
    pub fn schedule_claim(
        &self,
        project: &str,
        profile: &WatcherProfile,
        prompt: &str,
        seconds: i64,
        claim: Option<CountdownClaim>,
    ) -> u64 {
        let mut guard = self.lock();
        let state = guard.entry(project.to_owned()).or_default();
        state.token_seq += 1;
        let token = state.token_seq;
        let total = seconds.clamp(0, MAX_COUNTDOWN_SECONDS);
        let duration = Duration::from_secs(total as u64);
        let activity_seq = state.activity_seq;
        state.pending.insert(
            profile.id.clone(),
            PendingCountdown {
                token,
                watcher_id: profile.id.clone(),
                prompt: prompt.to_owned(),
                total_seconds: total,
                deadline: Instant::now() + duration,
                remaining: duration,
                paused: false,
                presence_aware: profile.presence_aware,
                activity_seq,
                claim,
            },
        );
        state.stops.remove(&profile.id);
        token
    }

    /// Records human activity and pauses every presence-aware running countdown.
    pub fn activity(&self, project: &str, kind: &str) -> usize {
        let mut guard = self.lock();
        let Some(state) = guard.get_mut(project) else {
            return 0;
        };
        state.activity_seq += 1;
        let now = Instant::now();
        let mut paused = 0;
        for pending in state.pending.values_mut() {
            if !pending.presence_aware || pending.paused {
                continue;
            }
            pending.remaining = pending.deadline.saturating_duration_since(now);
            pending.paused = true;
            paused += 1;
            state.stops.insert(
                pending.watcher_id.clone(),
                stop_now(
                    "activity",
                    format!("Countdown paused: human activity ({kind})."),
                ),
            );
        }
        paused
    }

    /// Cancels every pending countdown because the human took over with a turn.
    pub fn human_preempt(&self, project: &str, message: &str) -> usize {
        let mut guard = self.lock();
        let Some(state) = guard.get_mut(project) else {
            return 0;
        };
        state.activity_seq += 1;
        let keys: Vec<String> = state.pending.keys().cloned().collect();
        for key in &keys {
            state.pending.remove(key);
            state
                .stops
                .insert(key.clone(), stop_now("human", message.to_owned()));
        }
        keys.len()
    }

    /// Freezes one countdown; returns `None` when no countdown is pending.
    pub fn pause(&self, project: &str, watcher_id: &str) -> Option<CountdownView> {
        let mut guard = self.lock();
        let state = guard.get_mut(project)?;
        let now = Instant::now();
        let view = {
            let pending = state.pending.get_mut(watcher_id)?;
            if !pending.paused {
                pending.remaining = pending.deadline.saturating_duration_since(now);
                pending.paused = true;
            }
            pending.view()
        };
        state.stops.insert(
            watcher_id.to_owned(),
            stop_now("paused", "Countdown paused by the human.".to_owned()),
        );
        Some(view)
    }

    /// Resumes a paused countdown from its frozen remaining time.
    pub fn resume(&self, project: &str, watcher_id: &str) -> Option<CountdownView> {
        let mut guard = self.lock();
        let state = guard.get_mut(project)?;
        let view = {
            let pending = state.pending.get_mut(watcher_id)?;
            pending.deadline = Instant::now() + pending.remaining;
            pending.paused = false;
            pending.view()
        };
        state.stops.remove(watcher_id);
        Some(view)
    }

    /// Discards one pending countdown and wakes the human with a notice.
    pub fn cancel(&self, project: &str, watcher_id: &str) -> bool {
        let mut guard = self.lock();
        let Some(state) = guard.get_mut(project) else {
            return false;
        };
        if state.pending.remove(watcher_id).is_none() {
            return false;
        }
        state.stops.insert(
            watcher_id.to_owned(),
            stop_now("cancelled", "Countdown cancelled by the human.".to_owned()),
        );
        true
    }

    /// Cancels the countdown and hands the pending prompt to the human.
    pub fn take_over(&self, project: &str, watcher_id: &str) -> Option<String> {
        let mut guard = self.lock();
        let state = guard.get_mut(project)?;
        let pending = state.pending.remove(watcher_id)?;
        state.stops.insert(
            watcher_id.to_owned(),
            stop_now(
                "take_over",
                "Taken over by the human; prompt handed back to the composer.".to_owned(),
            ),
        );
        Some(pending.prompt)
    }

    /// Cancels every pending countdown; a halt vetoes all auto-continue turns.
    pub fn halt(&self, project: &str, actor_id: &str, actor_label: &str) {
        let mut guard = self.lock();
        let state = guard.entry(project.to_owned()).or_default();
        let mut keys: Vec<String> = state.pending.drain().map(|(key, _)| key).collect();
        if !keys.iter().any(|key| key == actor_id) {
            keys.push(actor_id.to_owned());
        }
        for key in keys {
            let message = if key == actor_id {
                format!("Halt: `{actor_label}` stopped automatic continuation.")
            } else {
                format!("Auto-continue vetoed: `{actor_label}` halted.")
            };
            state.stops.insert(key, stop_now("halt", message));
        }
    }

    /// Records one stop notice without touching a countdown.
    pub fn record_stop(&self, project: &str, watcher_id: &str, reason: &str, message: &str) {
        let mut guard = self.lock();
        let state = guard.entry(project.to_owned()).or_default();
        state
            .stops
            .insert(watcher_id.to_owned(), stop_now(reason, message.to_owned()));
    }

    /// Drops all in-memory countdowns and stops for a removed project.
    pub fn forget_project(&self, project: &str) {
        self.lock().remove(project);
    }

    /// Drops a stale stop notice, e.g. after a fresh manual check.
    pub fn clear_stop(&self, project: &str, watcher_id: &str) {
        let mut guard = self.lock();
        if let Some(state) = guard.get_mut(project) {
            state.stops.remove(watcher_id);
        }
    }

    /// Snapshot of pending countdowns and stop notices for the watcher list route.
    pub fn snapshot(
        &self,
        project: &str,
    ) -> (HashMap<String, CountdownView>, HashMap<String, StopView>) {
        let guard = self.lock();
        let Some(state) = guard.get(project) else {
            return (HashMap::new(), HashMap::new());
        };
        let countdowns = state
            .pending
            .iter()
            .map(|(id, pending)| (id.clone(), pending.view()))
            .collect();
        (countdowns, state.stops.clone())
    }

    /// Advances one countdown task without blocking.
    pub fn poll(&self, project: &str, watcher_id: &str, token: u64) -> CountdownPoll {
        let mut guard = self.lock();
        let Some(state) = guard.get_mut(project) else {
            return CountdownPoll::Gone;
        };
        let current_activity = state.activity_seq;
        let (token_matches, paused, needs_pause, deadline, prompt, watcher, claim) = {
            let Some(pending) = state.pending.get(watcher_id) else {
                return CountdownPoll::Gone;
            };
            (
                pending.token == token,
                pending.paused,
                pending.presence_aware && pending.activity_seq != current_activity,
                pending.deadline,
                pending.prompt.clone(),
                pending.watcher_id.clone(),
                pending.claim.clone(),
            )
        };
        if !token_matches {
            return CountdownPoll::Gone;
        }
        if paused {
            return CountdownPoll::Paused;
        }
        let now = Instant::now();
        if needs_pause {
            if let Some(pending) = state.pending.get_mut(watcher_id) {
                pending.remaining = deadline.saturating_duration_since(now);
                pending.paused = true;
            }
            state.stops.insert(
                watcher,
                stop_now(
                    "activity",
                    "Countdown paused: human activity was detected.".to_owned(),
                ),
            );
            return CountdownPoll::Paused;
        }
        if deadline > now {
            return CountdownPoll::Waiting(deadline - now);
        }
        state.pending.remove(watcher_id);
        match claim {
            Some(claim) => CountdownPoll::ReadyClaim(ReadyClaim { prompt, claim }),
            None => CountdownPoll::Ready(prompt),
        }
    }
}
