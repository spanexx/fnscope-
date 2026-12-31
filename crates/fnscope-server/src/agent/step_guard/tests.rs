//! Server watcher tests: classifier fail-closed, isolation, waits and cleanup.

use super::*;
use fnscope_agent::controller::step_guard::{StepLimitDecision, StepLimitGuard, StepLimitReport};
use fnscope_agent::CancelToken;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::assistant::{AssistantBackend, AssistantMessage};

struct StaticBackend {
    result: Result<String, String>,
    delay: Duration,
    calls: Arc<AtomicUsize>,
    classifier: Option<Arc<StaticBackend>>,
}

impl StaticBackend {
    fn reply(text: &str) -> Arc<Self> {
        Arc::new(Self {
            result: Ok(text.to_owned()),
            delay: Duration::ZERO,
            calls: Arc::new(AtomicUsize::new(0)),
            classifier: None,
        })
    }

    fn fail(error: &str) -> Arc<Self> {
        Arc::new(Self {
            result: Err(error.to_owned()),
            delay: Duration::ZERO,
            calls: Arc::new(AtomicUsize::new(0)),
            classifier: None,
        })
    }

    fn slow(delay: Duration) -> Arc<Self> {
        Arc::new(Self {
            result: Ok("YES".to_owned()),
            delay,
            calls: Arc::new(AtomicUsize::new(0)),
            classifier: None,
        })
    }
}

impl AssistantBackend for StaticBackend {
    fn answer(
        &self,
        _system: &str,
        _history: &[AssistantMessage],
        _prompt: &str,
        _image: Option<&str>,
    ) -> Result<String, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if !self.delay.is_zero() {
            std::thread::sleep(self.delay);
        }
        self.result.clone()
    }

    fn classifier_backend(&self) -> Option<Arc<dyn AssistantBackend>> {
        self.classifier
            .as_ref()
            .map(|backend| Arc::clone(backend) as Arc<dyn AssistantBackend>)
    }
}

fn report() -> StepLimitReport {
    StepLimitReport {
        step: 24,
        soft_limit: 24,
        auto_continues_used: 0,
        auto_continue_cap: 3,
        hard_step_cap: 192,
        tool_calls: 12,
        recent_tools: vec!["workspace.read_file|{}|ok".to_owned()],
        duplicate_calls: 0,
        alternating_calls: false,
        consecutive_failures: 0,
        open_tasks: vec!["Ship the watcher".to_owned()],
        last_text_excerpt: "Checking progress".to_owned(),
        elapsed_ms: Some(2_500),
        cancelled: false,
    }
}

fn watcher_for(backend: Arc<StaticBackend>, registry: Arc<StepLimitRegistry>) -> StepLimitWatcher {
    StepLimitWatcher::new(
        backend as Arc<dyn AssistantBackend>,
        None,
        "/work/project",
        "as_session",
        "s2",
        Some("turn_1".to_owned()),
    )
    .with_registry(registry)
    .with_timeouts(Duration::from_secs(1), Duration::from_millis(200))
}

#[test]
fn prompt_is_bounded_and_states_the_structured_budget() {
    let prompt = build_prompt(&report());
    assert!(prompt.contains("Should the agent continue automatically"));
    assert!(prompt.contains("Steps used: 24"));
    assert!(prompt.contains("auto-continues: 0/3"));
    assert!(prompt.contains("Open tasks: Ship the watcher"));
    assert!(prompt.contains("Last assistant text: Checking progress"));
    assert!(classifier_system().contains("YES or NO"));
}

#[test]
fn yes_continues_without_arming_a_wait() {
    let registry = Arc::new(StepLimitRegistry::new());
    let backend = StaticBackend::reply("YES\nREASON: still shrinking the failure");
    let mut watcher = watcher_for(Arc::clone(&backend), Arc::clone(&registry));
    let decision = watcher.judge(&report());
    assert!(
        matches!(decision, StepLimitDecision::Continue { reason } if reason.contains("still shrinking"))
    );
    assert_eq!(registry.pending_len(), 0);
    assert_eq!(backend.calls.load(Ordering::SeqCst), 1);
}

#[test]
fn no_malformed_and_failed_replies_fail_closed_to_ask_user() {
    for backend in [
        StaticBackend::reply("NO"),
        StaticBackend::reply("maybe later"),
        StaticBackend::reply(""),
        StaticBackend::fail("provider offline"),
    ] {
        let registry = Arc::new(StepLimitRegistry::new());
        let mut watcher = watcher_for(backend, Arc::clone(&registry));
        let decision = watcher.judge(&report());
        assert!(
            matches!(decision, StepLimitDecision::AskUser { .. }),
            "{decision:?}"
        );
        assert_eq!(registry.pending_len(), 1);
        drop(watcher);
        assert_eq!(registry.pending_len(), 0, "drop disarms the waiter");
    }
}

#[test]
fn deterministic_loop_veto_skips_the_classifier_and_asks_user() {
    let registry = Arc::new(StepLimitRegistry::new());
    let backend = StaticBackend::reply("YES");
    let mut watcher = watcher_for(Arc::clone(&backend), Arc::clone(&registry));
    let mut looped = report();
    looped.duplicate_calls = 2;
    let decision = watcher.judge(&looped);
    assert!(matches!(decision, StepLimitDecision::AskUser { .. }));
    assert_eq!(backend.calls.load(Ordering::SeqCst), 0);
    assert_eq!(registry.pending_len(), 1);
    drop(watcher);
}

#[test]
fn classifier_runs_on_the_isolated_backend_clone() {
    let registry = Arc::new(StepLimitRegistry::new());
    let original = StaticBackend::reply("NO");
    let original = Arc::new(StaticBackend {
        result: Err("main backend should not be used".to_owned()),
        delay: Duration::ZERO,
        calls: Arc::clone(&original.calls),
        classifier: Some(StaticBackend::reply("YES")),
    });
    let mut watcher = watcher_for(Arc::clone(&original), Arc::clone(&registry));
    let decision = watcher.judge(&report());
    assert!(matches!(decision, StepLimitDecision::Continue { .. }));
    assert_eq!(original.calls.load(Ordering::SeqCst), 0);
    assert_eq!(
        original
            .classifier
            .as_ref()
            .expect("classifier")
            .calls
            .load(Ordering::SeqCst),
        1
    );
}

#[test]
fn slow_classifier_times_out_to_ask_user_without_waiting_for_the_worker() {
    let registry = Arc::new(StepLimitRegistry::new());
    let backend = StaticBackend::slow(Duration::from_millis(300));
    let mut watcher = watcher_for(backend, Arc::clone(&registry))
        .with_timeouts(Duration::from_millis(20), Duration::from_millis(100));
    let started = Instant::now();
    let decision = watcher.judge(&report());
    assert!(matches!(decision, StepLimitDecision::AskUser { .. }));
    assert!(started.elapsed() < Duration::from_millis(200));
    drop(watcher);
    assert_eq!(registry.pending_len(), 0);
}

#[test]
fn continue_signal_resumes_the_exact_pending_waiter_once() {
    let registry = Arc::new(StepLimitRegistry::new());
    let mut watcher = watcher_for(StaticBackend::reply("NO"), Arc::clone(&registry));
    assert!(matches!(
        watcher.judge(&report()),
        StepLimitDecision::AskUser { .. }
    ));
    assert_eq!(registry.pending_len(), 1);
    let signalled = registry
        .signal_matching(
            "/work/project",
            Some("as_session"),
            Some("s2"),
            Some("turn_1"),
        )
        .expect("waiter");
    assert_eq!(signalled.scope_id, "s2");
    assert_eq!(signalled.turn_id.as_deref(), Some("turn_1"));
    assert_eq!(registry.pending_len(), 0);
    let continued = watcher.wait_for_user("s2", Some("turn_1"), &CancelToken::new());
    assert!(continued);
    assert!(registry
        .signal_matching("/work/project", Some("as_session"), Some("s2"), None)
        .is_none());
}

#[test]
fn wait_is_cancel_aware_and_cleans_up_on_cancel_timeout_and_wrong_scope() {
    let registry = Arc::new(StepLimitRegistry::new());
    let mut watcher = watcher_for(StaticBackend::reply("NO"), Arc::clone(&registry));
    assert!(matches!(
        watcher.judge(&report()),
        StepLimitDecision::AskUser { .. }
    ));
    assert!(registry
        .signal_matching("/work/other", Some("as_session"), Some("s2"), None)
        .is_none());
    assert!(registry
        .signal_matching("/work/project", Some("as_other"), Some("s2"), None)
        .is_none());
    let cancel = CancelToken::new();
    cancel.cancel();
    assert!(!watcher.wait_for_user("s2", Some("turn_1"), &cancel));
    assert_eq!(registry.pending_len(), 0);

    let mut timed = watcher_for(StaticBackend::reply("NO"), Arc::clone(&registry))
        .with_timeouts(Duration::from_secs(1), Duration::from_millis(15));
    assert!(matches!(
        timed.judge(&report()),
        StepLimitDecision::AskUser { .. }
    ));
    let started = Instant::now();
    assert!(!timed.wait_for_user("s2", Some("turn_1"), &CancelToken::new()));
    assert!(started.elapsed() < Duration::from_millis(150));
    assert_eq!(registry.pending_len(), 0);
}

#[test]
fn registry_isolates_concurrent_scopes_and_removes_only_its_own_slot() {
    let registry = Arc::new(StepLimitRegistry::new());
    let first_key = WaitKey {
        project_key: "/work/a".to_owned(),
        session_id: "as_1".to_owned(),
        scope_id: "s1".to_owned(),
        turn_id: None,
    };
    let second_key = WaitKey {
        project_key: "/work/b".to_owned(),
        session_id: "as_2".to_owned(),
        scope_id: "s1".to_owned(),
        turn_id: None,
    };
    let first = registry.arm(&first_key);
    let second = registry.arm(&second_key);
    assert_eq!(registry.pending_len(), 2);

    let signalled = registry
        .signal_matching("/work/a", None, Some("s1"), None)
        .expect("first");
    assert_eq!(signalled.scope_id, "s1");
    assert_eq!(
        first.wait(&CancelToken::new(), Duration::from_millis(10)),
        WaitOutcome::Continued
    );
    assert_eq!(registry.pending_len(), 1, "second wait stays armed");

    // Disarming with the wrong slot must not remove the second wait.
    registry.disarm(&second_key.map_key(), &first);
    assert_eq!(registry.pending_len(), 1);
    registry.disarm(&second_key.map_key(), &second);
    assert_eq!(registry.pending_len(), 0);
}
