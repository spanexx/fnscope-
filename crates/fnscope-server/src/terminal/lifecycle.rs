//! Expiry policy and pure lifecycle rules for shared PTY sessions.

use std::time::{Duration, Instant};

use super::session::{Owner, Session};

/// Default grace after an exited agent session before it is auto-retired.
pub const DEFAULT_AGENT_EXITED_TTL: Duration = Duration::from_secs(5);
/// Default TTL for an exited user shell before its buffer is dropped.
pub const DEFAULT_USER_EXITED_TTL: Duration = Duration::from_secs(300);
/// Default cadence of the background terminal session reaper.
pub const DEFAULT_SWEEP_INTERVAL: Duration = Duration::from_millis(200);

/// Configurable cleanup timing for a [`super::SessionRegistry`].
#[derive(Clone, Copy, Debug)]
pub struct LifecyclePolicy {
    /// Time an exited agent session stays visible before being reaped.
    pub agent_exited_ttl: Duration,
    /// Time an exited user shell stays visible before being reaped.
    pub user_exited_ttl: Duration,
    /// How often the background reaper checks for expired sessions.
    pub sweep_interval: Duration,
}

impl Default for LifecyclePolicy {
    fn default() -> Self {
        Self {
            agent_exited_ttl: DEFAULT_AGENT_EXITED_TTL,
            user_exited_ttl: DEFAULT_USER_EXITED_TTL,
            sweep_interval: DEFAULT_SWEEP_INTERVAL,
        }
    }
}

impl LifecyclePolicy {
    /// True when an exited session has passed its owner TTL or per-session grace.
    pub(super) fn expired(&self, session: &Session, now: Instant) -> bool {
        let Some(exited_at) = session.exited_at() else {
            return false;
        };
        let grace = session.retire_grace().unwrap_or(match session.owner {
            Owner::Agent => self.agent_exited_ttl,
            Owner::User => self.user_exited_ttl,
        });
        now.saturating_duration_since(exited_at) >= grace
    }
}

/// Removes every expired session from the map and returns them for outside-lock killing.
pub(super) fn prune_expired_locked(
    sessions: &mut std::collections::HashMap<String, std::sync::Arc<Session>>,
    now: Instant,
    policy: &LifecyclePolicy,
    removed: &mut Vec<std::sync::Arc<Session>>,
) {
    let expired: Vec<String> = sessions
        .iter()
        .filter_map(|(id, session)| policy.expired(session, now).then(|| id.clone()))
        .collect();
    for id in expired {
        if let Some(session) = sessions.remove(&id) {
            removed.push(session);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn policy_defaults_bound_agent_and_user_session_lifetimes() {
        let policy = LifecyclePolicy::default();
        assert_eq!(policy.agent_exited_ttl, Duration::from_secs(5));
        assert_eq!(policy.user_exited_ttl, Duration::from_secs(300));
        assert!(policy.sweep_interval < Duration::from_secs(1));
    }
}
