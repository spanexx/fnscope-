use super::{
    idle_reap_decision, IdleDecision, IdleObservation, IdleShutdownPolicy,
    DEFAULT_IDLE_SHUTDOWN_SECS, IDLE_SHUTDOWN_ENV, MAX_IDLE_SHUTDOWN_SECS,
};
use std::time::Duration;

#[test]
fn policy_defaults_env_override_zero_invalid_and_clamp() {
    assert_eq!(IDLE_SHUTDOWN_ENV, "FNSCOPE_OPENCODE_IDLE_SHUTDOWN_SECS");
    let default = Some(Duration::from_secs(DEFAULT_IDLE_SHUTDOWN_SECS));
    assert_eq!(IdleShutdownPolicy::from_raw(None).timeout(), default);
    assert_eq!(IdleShutdownPolicy::from_raw(Some("")).timeout(), default);
    assert_eq!(IdleShutdownPolicy::from_raw(Some("  ")).timeout(), default);
    assert_eq!(
        IdleShutdownPolicy::from_raw(Some("45")).timeout(),
        Some(Duration::from_secs(45))
    );
    assert_eq!(
        IdleShutdownPolicy::from_raw(Some(" 45 ")).timeout(),
        Some(Duration::from_secs(45))
    );
    assert_eq!(
        IdleShutdownPolicy::from_raw(Some("0")),
        IdleShutdownPolicy::disabled()
    );
    assert!(!IdleShutdownPolicy::from_raw(Some("0")).is_enabled());
    assert_eq!(
        IdleShutdownPolicy::from_raw(Some("not-a-number")).timeout(),
        default
    );
    assert_eq!(IdleShutdownPolicy::from_raw(Some("-5")).timeout(), default);
    assert_eq!(
        IdleShutdownPolicy::from_raw(Some("999999999999999999999999")).timeout(),
        default
    );
    let over = (MAX_IDLE_SHUTDOWN_SECS + 10).to_string();
    assert_eq!(
        IdleShutdownPolicy::from_raw(Some(&over)).timeout(),
        Some(Duration::from_secs(MAX_IDLE_SHUTDOWN_SECS))
    );
    assert_eq!(
        IdleShutdownPolicy::from_secs(u64::MAX).timeout(),
        Some(Duration::from_secs(MAX_IDLE_SHUTDOWN_SECS))
    );
    assert_eq!(
        IdleShutdownPolicy::from_secs(0),
        IdleShutdownPolicy::disabled()
    );
}

fn observation() -> IdleObservation {
    IdleObservation {
        timeout: Some(Duration::from_secs(5)),
        idle_for: Duration::from_secs(5),
        active_leases: 0,
        scheduled_generation: 2,
        current_generation: 2,
        scheduled_epoch: 7,
        current_epoch: 7,
    }
}

#[test]
fn idle_decision_reaps_only_when_due_unleased_and_fenced() {
    assert_eq!(idle_reap_decision(&observation()), IdleDecision::Reap);
    let mut longer = observation();
    longer.idle_for = Duration::from_secs(30);
    assert_eq!(idle_reap_decision(&longer), IdleDecision::Reap);

    let mut not_due = observation();
    not_due.idle_for = Duration::from_secs(4);
    assert_eq!(idle_reap_decision(&not_due), IdleDecision::KeepWaiting);

    let mut leased = observation();
    leased.active_leases = 1;
    assert_eq!(idle_reap_decision(&leased), IdleDecision::KeepWaiting);

    let mut disabled = observation();
    disabled.timeout = None;
    assert_eq!(idle_reap_decision(&disabled), IdleDecision::KeepWaiting);

    let mut stale_sidecar = observation();
    stale_sidecar.current_generation = 3;
    assert_eq!(
        idle_reap_decision(&stale_sidecar),
        IdleDecision::KeepWaiting
    );

    let mut stale_epoch = observation();
    stale_epoch.current_epoch = 8;
    assert_eq!(idle_reap_decision(&stale_epoch), IdleDecision::KeepWaiting);
}
