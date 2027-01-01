//! Idle-shutdown policy and lease lifecycle for OpenCode sidecars.
//!
//! This module owns one job: deciding when an unused sidecar may be shut down
//! and fencing timer callbacks against leases, re-acquisition and respawns.
//! Process spawning and configuration stay in `opencode.rs`; that adapter plugs
//! in through `IdleSidecar` and receives RAII `SidecarLease` guards.

use std::time::Duration;

mod pool;
mod timer;

pub(crate) use pool::{SidecarLease, SidecarPool};
#[cfg(test)]
pub(crate) use timer::ThreadTimerScheduler;

/// Environment variable overriding the sidecar idle timeout, in seconds.
pub(crate) const IDLE_SHUTDOWN_ENV: &str = "FNSCOPE_OPENCODE_IDLE_SHUTDOWN_SECS";
/// Default idle timeout before an unused OpenCode sidecar is shut down.
pub(crate) const DEFAULT_IDLE_SHUTDOWN_SECS: u64 = 120;
/// Upper bound for a configured idle timeout; longer values are clamped.
pub(crate) const MAX_IDLE_SHUTDOWN_SECS: u64 = 24 * 60 * 60;

/// Resolved idle-shutdown timeout. `None` means idle shutdown is disabled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct IdleShutdownPolicy {
    timeout: Option<Duration>,
}

impl IdleShutdownPolicy {
    /// Disables idle shutdown, used by explicit `0` and deterministic tests.
    pub(crate) const fn disabled() -> Self {
        Self { timeout: None }
    }

    /// Builds a policy from seconds: `0` disables and values above the cap clamp.
    pub(crate) fn from_secs(secs: u64) -> Self {
        if secs == 0 {
            Self::disabled()
        } else {
            Self {
                timeout: Some(Duration::from_secs(secs.min(MAX_IDLE_SHUTDOWN_SECS))),
            }
        }
    }

    /// Parses an optional env value; unset, blank or invalid falls back to the default.
    pub(crate) fn from_raw(raw: Option<&str>) -> Self {
        let Some(value) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
            return Self::from_secs(DEFAULT_IDLE_SHUTDOWN_SECS);
        };
        match value.parse::<u64>() {
            Ok(secs) => Self::from_secs(secs),
            Err(_) => Self::from_secs(DEFAULT_IDLE_SHUTDOWN_SECS),
        }
    }

    /// Reads the override from the process environment once at manager creation.
    pub(crate) fn from_env() -> Self {
        Self::from_raw(std::env::var(IDLE_SHUTDOWN_ENV).ok().as_deref())
    }

    /// Configured timeout; `None` means an idle sidecar is kept indefinitely.
    pub(crate) fn timeout(&self) -> Option<Duration> {
        self.timeout
    }

    /// True when idle shutdown is active for this policy.
    pub(crate) fn is_enabled(&self) -> bool {
        self.timeout.is_some()
    }
}

/// Everything one idle-timer callback must check before shutting a sidecar down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct IdleObservation {
    /// Configured timeout; `None` keeps the sidecar alive forever.
    pub(crate) timeout: Option<Duration>,
    /// How long the sidecar has been unused at the callback instant.
    pub(crate) idle_for: Duration,
    /// Leases currently holding the sidecar; any lease blocks shutdown.
    pub(crate) active_leases: usize,
    /// Sidecar generation captured when this timer was scheduled.
    pub(crate) scheduled_generation: u64,
    /// Sidecar generation currently stored for the key.
    pub(crate) current_generation: u64,
    /// Idle epoch captured when this timer was scheduled.
    pub(crate) scheduled_epoch: u64,
    /// Idle epoch currently stored for the entry.
    pub(crate) current_epoch: u64,
}

/// Outcome of one idle-timer check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IdleDecision {
    /// Not safe or not due; the sidecar stays in the pool.
    KeepWaiting,
    /// Unused, due and fenced to the same generation; shut the sidecar down.
    Reap,
}

/// Pure idle-shutdown decision so fencing rules are testable without threads.
pub(crate) fn idle_reap_decision(observation: &IdleObservation) -> IdleDecision {
    let Some(timeout) = observation.timeout else {
        return IdleDecision::KeepWaiting;
    };
    if observation.active_leases > 0 {
        return IdleDecision::KeepWaiting;
    }
    if observation.scheduled_generation != observation.current_generation {
        return IdleDecision::KeepWaiting;
    }
    if observation.scheduled_epoch != observation.current_epoch {
        return IdleDecision::KeepWaiting;
    }
    if observation.idle_for >= timeout {
        IdleDecision::Reap
    } else {
        IdleDecision::KeepWaiting
    }
}

/// Process/temp-state adapter the lifecycle coordinator shuts down when idle.
pub(crate) trait IdleSidecar: Send + Sync + 'static {
    /// Terminates the process tree and removes temp files; idempotent, called under pool lock.
    fn shutdown_idle(&self);

    /// Relinquishes shared temp paths so a replaced sidecar's later drop cannot
    /// delete a replacement's directory. Default is a no-op.
    fn release_temp_ownership(&self) {}
}

/// Monotonic millisecond clock so idle deadlines are deterministic in tests.
pub(crate) trait SidecarClock: Send + Sync + 'static {
    /// Milliseconds since an arbitrary fixed origin; only differences matter.
    fn now_ms(&self) -> u64;
}

/// Cancellation handle for one scheduled idle timer.
pub(crate) trait TimerToken: Send + Sync {
    /// Signals the pending timer not to run; non-blocking and safe under the pool lock.
    fn cancel(&self);

    /// Waits for a scheduler-owned timer thread to exit; non-blocking for fakes.
    fn wait_finished(&self);
}

/// Schedules one cancellable wake-up so no permanent polling thread is needed.
pub(crate) trait TimerScheduler: Send + Sync + 'static {
    /// Runs `callback` once after `delay` unless the returned token is cancelled.
    fn schedule(
        &self,
        delay: Duration,
        callback: Box<dyn FnOnce() + Send + 'static>,
    ) -> Box<dyn TimerToken>;
}

#[cfg(test)]
#[path = "opencode_lifecycle_policy_tests.rs"]
mod policy_tests;

#[cfg(test)]
#[path = "opencode_lifecycle_test_support.rs"]
mod support;

#[cfg(test)]
#[path = "opencode_lifecycle_lease_tests.rs"]
mod lease_tests;

#[cfg(test)]
#[path = "opencode_lifecycle_cleanup_tests.rs"]
mod cleanup_tests;
