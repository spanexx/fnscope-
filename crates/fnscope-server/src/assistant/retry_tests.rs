//! Retry policy and runner unit tests.

use super::*;

fn policy(max_attempts: u32, base_delay_ms: u64, max_delay_ms: u64) -> RetryPolicy {
    RetryPolicy {
        max_attempts,
        base_delay_ms,
        max_delay_ms,
    }
}

#[test]
fn provider_retry_default_policy_backs_off_exponentially_and_caps_retry_after() {
    let policy = RetryPolicy::default();
    assert_eq!(policy.max_attempts, 8);
    assert_eq!(policy.base_delay_ms, 1_000);
    assert_eq!(policy.max_delay_ms, 30_000);
    let delays: Vec<u64> = (0..7)
        .map(|index| policy.delay(index, None).as_millis() as u64)
        .collect();
    assert_eq!(
        delays,
        vec![1_000, 2_000, 4_000, 8_000, 16_000, 30_000, 30_000]
    );
    assert_eq!(policy.delay(0, Some(2)), Duration::from_secs(2));
    assert_eq!(policy.delay(0, Some(60)), Duration::from_secs(30));
    assert_eq!(policy.delay(5, Some(60)), Duration::from_secs(30));
    assert_eq!(retry_delay(0, None), Duration::from_millis(1_000));
    assert_eq!(retry_delay(1, None), Duration::from_millis(2_000));
    assert_eq!(retry_delay(9, None), Duration::from_millis(30_000));
    assert_eq!(retry_delay(0, Some(0)), Duration::from_millis(0));
}

#[test]
fn provider_retry_status_and_transport_classification_is_conservative() {
    for status in [408, 409, 425, 429, 500, 502, 503, 504, 524] {
        assert!(is_retryable_status(status), "{status} should retry");
    }
    for status in [200, 301, 400, 401, 403, 404, 413, 422, 501] {
        assert!(!is_retryable_status(status), "{status} must not retry");
    }
    for text in [
        "io: Connection refused (os error 111)",
        "connection reset by peer",
        "io: Connection aborted (os error 103)",
        "timeout: request timed out",
        "host not found",
        "dns error: temporary failure in name resolution",
        "io: unexpected end of file",
        "network is unreachable",
        "broken pipe",
        "TLS handshake failed",
        "http: response body closed before message completed",
        "connection failed",
    ] {
        assert!(is_retryable_transport(text), "{text} should retry");
    }
    for text in [
        "bad uri: relative URL without a base",
        "io: Permission denied (os error 13)",
        "invalid proxy url",
        "http: invalid header value",
        "assistant returned a non-JSON body",
    ] {
        assert!(!is_retryable_transport(text), "{text} must not retry");
    }
    assert_eq!(
        transport_reason("io: Connection refused (os error 111)"),
        "connection refused"
    );
    assert_eq!(transport_reason("host not found"), "DNS lookup failed");
    assert_eq!(
        transport_reason("io: unexpected end of file"),
        "connection closed early"
    );
    assert_eq!(
        transport_reason("timeout: request timed out"),
        "request timed out"
    );
    assert_eq!(
        transport_reason("TLS handshake failed"),
        "TLS handshake failed"
    );
    assert_eq!(
        transport_reason("bad uri: x\nsecond line"),
        "bad uri: x second line"
    );
}

#[test]
fn provider_retry_send_with_retry_emits_waits_then_one_resolved_after_success() {
    let policy = policy(8, 1, 5);
    let cancel = CancelToken::new();
    let replies = vec![
        Err(RetryFailure::Status {
            status: 503,
            retry_after_secs: None,
            detail: "overloaded".to_owned(),
        }),
        Err(RetryFailure::Transport {
            reason: "connection refused".to_owned(),
        }),
        Ok("body"),
    ];
    let mut index = 0usize;
    let mut seen = Vec::new();
    let result = {
        let mut observe = |update| seen.push(update);
        send_with_retry(policy, &cancel, &mut observe, || {
            let reply = replies[index].clone();
            index += 1;
            reply
        })
    };
    assert_eq!(result, Ok("body"));
    assert_eq!(index, 3);
    assert_eq!(
        seen,
        vec![
            ProviderRetryUpdate::Retrying {
                attempt: 1,
                max_attempts: 8,
                delay_ms: 1,
                reason: "HTTP 503".to_owned(),
            },
            ProviderRetryUpdate::Retrying {
                attempt: 2,
                max_attempts: 8,
                delay_ms: 2,
                reason: "connection refused".to_owned(),
            },
            ProviderRetryUpdate::Resolved { retries: 2 },
        ]
    );
}

#[test]
fn provider_retry_retry_after_is_capped_in_the_scheduled_wait() {
    let policy = policy(2, 1, 10);
    let cancel = CancelToken::new();
    let mut attempts = 0u32;
    let mut seen = Vec::new();
    let result = {
        let mut observe = |update| seen.push(update);
        send_with_retry(policy, &cancel, &mut observe, || {
            attempts += 1;
            if attempts == 1 {
                Err(RetryFailure::Status {
                    status: 429,
                    retry_after_secs: Some(60),
                    detail: String::new(),
                })
            } else {
                Ok("done")
            }
        })
    };
    assert_eq!(result, Ok("done"));
    assert_eq!(
        seen,
        vec![
            ProviderRetryUpdate::Retrying {
                attempt: 1,
                max_attempts: 2,
                delay_ms: 10,
                reason: "HTTP 429".to_owned(),
            },
            ProviderRetryUpdate::Resolved { retries: 1 },
        ]
    );
}

#[test]
fn provider_retry_a_first_try_success_emits_no_retry_updates() {
    let policy = policy(4, 10_000, 30_000);
    let cancel = CancelToken::new();
    let mut attempts = 0u32;
    let mut seen = Vec::new();
    let started = Instant::now();
    let result = {
        let mut observe = |update| seen.push(update);
        send_with_retry(policy, &cancel, &mut observe, || {
            attempts += 1;
            Ok("body")
        })
    };
    assert_eq!(result, Ok("body"));
    assert_eq!(attempts, 1);
    assert!(seen.is_empty());
    assert!(started.elapsed() < Duration::from_millis(200));
}

#[test]
fn provider_retry_exhausted_retries_report_attempts_and_reason_without_a_resolved_update() {
    let policy = policy(3, 1, 2);
    let cancel = CancelToken::new();
    let mut attempts = 0u32;
    let mut seen = Vec::new();
    let result: Result<(), String> = {
        let mut observe = |update| seen.push(update);
        send_with_retry(policy, &cancel, &mut observe, || {
            attempts += 1;
            Err(RetryFailure::Status {
                status: 429,
                retry_after_secs: None,
                detail: "slow down".to_owned(),
            })
        })
    };
    let error = result.expect_err("exhausted");
    assert_eq!(attempts, 3);
    assert!(error.contains("after 3 attempts"), "{error}");
    assert!(error.contains("HTTP 429"), "{error}");
    assert!(error.contains("slow down"), "{error}");
    assert_eq!(
        seen,
        vec![
            ProviderRetryUpdate::Retrying {
                attempt: 1,
                max_attempts: 3,
                delay_ms: 1,
                reason: "HTTP 429".to_owned(),
            },
            ProviderRetryUpdate::Retrying {
                attempt: 2,
                max_attempts: 3,
                delay_ms: 2,
                reason: "HTTP 429".to_owned(),
            },
        ]
    );
}

#[test]
fn provider_retry_no_sleep_happens_once_the_max_attempt_budget_is_spent() {
    let policy = policy(1, 10_000, 30_000);
    let cancel = CancelToken::new();
    let mut attempts = 0u32;
    let mut seen = Vec::new();
    let started = Instant::now();
    let result: Result<(), String> = {
        let mut observe = |update| seen.push(update);
        send_with_retry(policy, &cancel, &mut observe, || {
            attempts += 1;
            Err(RetryFailure::Transport {
                reason: "connection refused".to_owned(),
            })
        })
    };
    let error = result.expect_err("exhausted");
    assert_eq!(attempts, 1);
    assert!(
        seen.is_empty(),
        "no wait is scheduled after the last attempt"
    );
    assert!(started.elapsed() < Duration::from_millis(200));
    assert!(error.contains("after 1 attempts"), "{error}");
    assert!(error.contains("connection refused"), "{error}");
}

#[test]
fn provider_retry_fatal_failures_are_returned_without_retry_or_sleep() {
    let policy = policy(4, 10_000, 30_000);
    let cancel = CancelToken::new();
    let mut attempts = 0u32;
    let mut seen = Vec::new();
    let started = Instant::now();
    let result: Result<(), String> = {
        let mut observe = |update| seen.push(update);
        send_with_retry(policy, &cancel, &mut observe, || {
            attempts += 1;
            Err(RetryFailure::Fatal {
                message: "provider returned HTTP 401: invalid key".to_owned(),
            })
        })
    };
    assert_eq!(
        result.expect_err("fatal"),
        "provider returned HTTP 401: invalid key"
    );
    assert_eq!(attempts, 1);
    assert!(seen.is_empty());
    assert!(started.elapsed() < Duration::from_millis(200));
}

#[test]
fn provider_retry_cancellation_during_retry_wait_stops_promptly_without_another_attempt() {
    let policy = policy(4, 5_000, 5_000);
    let cancel = CancelToken::new();
    let for_thread = cancel.clone();
    let canceller = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(40));
        for_thread.cancel();
    });
    let mut attempts = 0u32;
    let mut seen = Vec::new();
    let started = Instant::now();
    let result: Result<(), String> = {
        let mut observe = |update| seen.push(update);
        send_with_retry(policy, &cancel, &mut observe, || {
            attempts += 1;
            Err(RetryFailure::Status {
                status: 503,
                retry_after_secs: None,
                detail: String::new(),
            })
        })
    };
    let elapsed = started.elapsed();
    canceller.join().expect("canceller");
    assert_eq!(attempts, 1, "no request after cancel");
    assert!(
        elapsed < Duration::from_millis(500),
        "cancel waited {elapsed:?}"
    );
    let error = result.expect_err("cancelled");
    assert!(error.contains("cancelled"), "{error}");
    assert_eq!(
        seen,
        vec![ProviderRetryUpdate::Retrying {
            attempt: 1,
            max_attempts: 4,
            delay_ms: 5_000,
            reason: "HTTP 503".to_owned(),
        }]
    );
}

#[test]
fn provider_retry_an_already_cancelled_token_never_starts_an_attempt() {
    let cancel = CancelToken::new();
    cancel.cancel();
    let mut attempts = 0u32;
    let mut seen = Vec::new();
    let result: Result<(), String> = {
        let mut observe = |update| seen.push(update);
        send_with_retry(RetryPolicy::default(), &cancel, &mut observe, || {
            attempts += 1;
            Ok(())
        })
    };
    assert!(result.expect_err("cancelled").contains("cancelled"));
    assert_eq!(attempts, 0);
    assert!(seen.is_empty());
}

#[test]
fn provider_retry_sleep_interruptible_stops_early_only_when_cancelled() {
    let cancel = CancelToken::new();
    let started = Instant::now();
    assert!(sleep_interruptible(&cancel, Duration::from_millis(20)));
    assert!(started.elapsed() >= Duration::from_millis(10));

    let cancelled = CancelToken::new();
    cancelled.cancel();
    let started = Instant::now();
    assert!(!sleep_interruptible(&cancelled, Duration::from_secs(5)));
    assert!(started.elapsed() < Duration::from_millis(100));

    let cancel = CancelToken::new();
    let for_thread = cancel.clone();
    let canceller = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        for_thread.cancel();
    });
    let started = Instant::now();
    assert!(!sleep_interruptible(&cancel, Duration::from_secs(5)));
    let elapsed = started.elapsed();
    canceller.join().expect("canceller");
    assert!(
        elapsed < Duration::from_millis(500),
        "sleep waited {elapsed:?}"
    );
}

#[test]
fn provider_retry_retry_scope_emits_one_resolved_update_across_fallback_requests() {
    let mut seen = Vec::new();
    {
        let mut observe = |update| seen.push(update);
        let mut scope = RetryScope::new(&mut observe);
        scope.observe(ProviderRetryUpdate::Retrying {
            attempt: 1,
            max_attempts: 8,
            delay_ms: 1_000,
            reason: "HTTP 503".to_owned(),
        });
        scope.observe(ProviderRetryUpdate::Resolved { retries: 1 });
        scope.observe(ProviderRetryUpdate::Retrying {
            attempt: 1,
            max_attempts: 8,
            delay_ms: 1_000,
            reason: "connection refused".to_owned(),
        });
        scope.finish(true);
    }
    assert_eq!(
        seen,
        vec![
            ProviderRetryUpdate::Retrying {
                attempt: 1,
                max_attempts: 8,
                delay_ms: 1_000,
                reason: "HTTP 503".to_owned(),
            },
            ProviderRetryUpdate::Retrying {
                attempt: 1,
                max_attempts: 8,
                delay_ms: 1_000,
                reason: "connection refused".to_owned(),
            },
            ProviderRetryUpdate::Resolved { retries: 2 },
        ]
    );

    let mut failed = Vec::new();
    {
        let mut observe = |update| failed.push(update);
        let mut scope = RetryScope::new(&mut observe);
        scope.observe(ProviderRetryUpdate::Retrying {
            attempt: 1,
            max_attempts: 2,
            delay_ms: 1_000,
            reason: "HTTP 503".to_owned(),
        });
        scope.finish(false);
    }
    assert_eq!(failed.len(), 1);
}
