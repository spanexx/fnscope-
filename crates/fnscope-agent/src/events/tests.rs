//! Event contract serialization tests.

use super::*;

use super::*;

#[test]
fn event_kinds_and_payloads_stay_stable() {
    let event = AgentEvent::Observation {
        call_id: "call-1".to_owned(),
        ok: true,
        summary: "42 lines".to_owned(),
        simulated: false,
        duration_ms: Some(4),
        child_scope_id: Some("s2.1".to_owned()),
        output: Some("{\"lines\":42}".to_owned()),
    };
    assert_eq!(event.kind(), "Observation");
    assert_eq!(event.call_id(), Some("call-1"));
    let payload = event.payload();
    assert_eq!(payload["ok"], true);
    assert_eq!(payload["callId"], "call-1");
    assert_eq!(payload["childScopeId"], "s2.1");
    assert!(payload.get("kind").is_none());

    let opened = AgentEvent::ScopeOpened {
        scope_id: "s2".to_owned(),
        assistant_seq: 2,
        mode: "build".to_owned(),
        title: "Execution Scope".to_owned(),
    };
    assert_eq!(opened.kind(), "ScopeOpened");
    assert_eq!(opened.call_id(), None);
    assert_eq!(opened.payload()["scopeId"], "s2");
}

#[test]
fn compaction_events_serialize_camel_case_payloads() {
    let started = AgentEvent::CompactionStarted {
        reason: "auto".to_owned(),
        model: Some("opencode/model".to_owned()),
        tokens_before: 170_500,
        ceiling: 170_000,
    };
    assert_eq!(started.kind(), "CompactionStarted");
    assert_eq!(started.call_id(), None);
    let payload = started.payload();
    assert_eq!(payload["reason"], "auto");
    assert_eq!(payload["model"], "opencode/model");
    assert_eq!(payload["tokensBefore"], 170_500);
    assert_eq!(payload["ceiling"], 170_000);
    assert!(payload.get("kind").is_none());

    let completed = AgentEvent::CompactionCompleted {
        reason: "manual".to_owned(),
        summary: "## Objective\n- Ship".to_owned(),
        through_seq: 12,
        tokens_before: 90_000,
        tokens_after: 18_000,
        model: None,
    };
    assert_eq!(completed.kind(), "CompactionCompleted");
    let payload = completed.payload();
    assert_eq!(payload["throughSeq"], 12);
    assert_eq!(payload["tokensBefore"], 90_000);
    assert_eq!(payload["tokensAfter"], 18_000);
    assert!(payload.get("model").is_none());

    let failed = AgentEvent::CompactionFailed {
        reason: "auto".to_owned(),
        error: "provider unavailable".to_owned(),
    };
    assert_eq!(failed.kind(), "CompactionFailed");
    assert_eq!(failed.payload()["error"], "provider unavailable");

    let queued = AgentEvent::CompactionQueued {
        reason: "manual".to_owned(),
    };
    assert_eq!(queued.kind(), "CompactionQueued");
    assert_eq!(queued.payload()["reason"], "manual");
}

#[test]
fn provider_retry_events_serialize_camel_case_payloads() {
    let retrying = AgentEvent::ProviderRetrying {
        attempt: 2,
        max_attempts: 8,
        delay_ms: 4_000,
        reason: "HTTP 503".to_owned(),
    };
    assert_eq!(retrying.kind(), "ProviderRetrying");
    assert_eq!(retrying.call_id(), None);
    let payload = retrying.payload();
    assert_eq!(payload["attempt"], 2);
    assert_eq!(payload["maxAttempts"], 8);
    assert_eq!(payload["delayMs"], 4_000);
    assert_eq!(payload["reason"], "HTTP 503");
    assert!(payload.get("kind").is_none());
    let wire = serde_json::to_value(&retrying).expect("wire");
    assert_eq!(wire["kind"], "ProviderRetrying");
    assert_eq!(wire["maxAttempts"], 8);
    assert_eq!(wire["delayMs"], 4_000);

    let resolved = AgentEvent::ProviderRetryResolved { retries: 2 };
    assert_eq!(resolved.kind(), "ProviderRetryResolved");
    assert_eq!(resolved.call_id(), None);
    let payload = resolved.payload();
    assert_eq!(payload["retries"], 2);
    assert!(payload.get("kind").is_none());
}

#[test]
fn previews_are_bounded_without_splitting_utf8() {
    assert_eq!(args_preview(&json!({ "a": 1 }), 30), "{\"a\":1}");
    let long = args_preview(&json!({ "text": "é".repeat(100) }), 10);
    assert_eq!(long.chars().count(), 10);
    assert!(long.ends_with('…'));
}
