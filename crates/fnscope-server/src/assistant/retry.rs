//! Provider request retry policy, classification and cancellation-aware waits.
//!
//! One logical HTTP request is attempted at most `max_attempts` times. Only
//! transient failures (rate limits, overloads, transport drops) are retried;
//! client errors surface immediately. Delays stay deterministic so tests and
//! retained logs can assert them.

use fnscope_agent::{CancelToken, ProviderRetryUpdate};
use std::time::{Duration, Instant};

use super::STREAM_CANCELLED_ERROR;

/// Attempts for one provider request before the failure is returned.
pub(crate) const PROVIDER_ATTEMPTS: u32 = 8;
/// First backoff for a retryable provider failure; doubles per retry.
pub(crate) const PROVIDER_BASE_DELAY_MS: u64 = 1_000;
/// Longest single backoff, so one turn never stalls for long.
pub(crate) const PROVIDER_MAX_DELAY_MS: u64 = 30_000;

/// Retry budget and backoff for one provider HTTP request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RetryPolicy {
    /// Total requests allowed, including the first request.
    pub(crate) max_attempts: u32,
    /// First backoff before a retry; doubles each retry.
    pub(crate) base_delay_ms: u64,
    /// Cap for exponential backoff and provider `Retry-After` hints.
    pub(crate) max_delay_ms: u64,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_attempts: PROVIDER_ATTEMPTS,
            base_delay_ms: PROVIDER_BASE_DELAY_MS,
            max_delay_ms: PROVIDER_MAX_DELAY_MS,
        }
    }
}

impl RetryPolicy {
    /// Backoff before one retry; `retry_index` is 0-based (first retry = 0).
    ///
    /// A numeric `Retry-After` wins and is capped at `max_delay_ms`; otherwise
    /// the delay doubles from `base_delay_ms` and stops at the cap.
    pub(crate) fn delay(&self, retry_index: u32, retry_after_secs: Option<u64>) -> Duration {
        if let Some(secs) = retry_after_secs {
            return Duration::from_millis(secs.saturating_mul(1_000).min(self.max_delay_ms));
        }
        let doubled = self
            .base_delay_ms
            .saturating_mul(1u64 << retry_index.min(6));
        Duration::from_millis(doubled.min(self.max_delay_ms))
    }
}

/// Backoff for one retry using the default policy; 0-based retry index.
pub(crate) fn retry_delay(attempt: u32, retry_after_secs: Option<u64>) -> Duration {
    RetryPolicy::default().delay(attempt, retry_after_secs)
}

/// True for provider statuses worth retrying: rate limit, overload, timeout.
pub(crate) fn is_retryable_status(status: u16) -> bool {
    matches!(status, 408 | 409 | 425 | 429 | 500 | 502 | 503 | 504 | 524)
}

/// True when a transport error text describes a transient network failure.
pub(crate) fn is_retryable_transport(error: &str) -> bool {
    let text = error.to_ascii_lowercase();
    const RETRYABLE: &[&str] = &[
        "refused",
        "reset",
        "aborted",
        "timed out",
        "timeout",
        "host not found",
        "dns",
        "failed to lookup",
        "name or service not known",
        "no such host",
        "unexpected eof",
        "eof",
        "end of file",
        "closed before message completed",
        "network is unreachable",
        "network unreachable",
        "no route to host",
        "broken pipe",
        "handshake",
        "tls alert",
        "connection failed",
        "connect error",
        "connection closed",
        "temporarily unavailable",
        "would block",
        "try again",
    ];
    RETRYABLE.iter().any(|needle| text.contains(needle))
}

/// Collapses a transport error into a short, stable retry reason.
pub(crate) fn transport_reason(error: &str) -> String {
    let text = error.to_ascii_lowercase();
    const LABELS: &[(&[&str], &str)] = &[
        (&["refused"], "connection refused"),
        (&["reset"], "connection reset"),
        (&["aborted"], "connection aborted"),
        (&["timed out", "timeout"], "request timed out"),
        (&["handshake", "tls alert"], "TLS handshake failed"),
        (
            &["host not found", "dns", "lookup", "resolve"],
            "DNS lookup failed",
        ),
        (
            &[
                "network is unreachable",
                "network unreachable",
                "no route to host",
            ],
            "network unreachable",
        ),
        (&["broken pipe"], "broken pipe"),
        (
            &[
                "unexpected eof",
                "eof",
                "end of file",
                "closed before message completed",
                "connection closed",
            ],
            "connection closed early",
        ),
        (&["connection failed", "connect error"], "connection failed"),
    ];
    for (needles, label) in LABELS {
        if needles.iter().any(|needle| text.contains(needle)) {
            return (*label).to_owned();
        }
    }
    sanitize_reason(error)
}

/// Keeps a fallback reason single-line and bounded.
fn sanitize_reason(reason: &str) -> String {
    let cleaned: String = reason
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect();
    let compact = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.chars().count() <= 80 {
        compact
    } else {
        format!("{}…", compact.chars().take(79).collect::<String>())
    }
}

/// One failed provider attempt, already classified for the retry decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RetryFailure {
    /// A retryable HTTP status with its optional `Retry-After` and detail.
    Status {
        status: u16,
        retry_after_secs: Option<u64>,
        detail: String,
    },
    /// A retryable transport failure with a concise sanitized reason.
    Transport { reason: String },
    /// A non-retryable failure returned to the caller immediately.
    Fatal { message: String },
}

impl RetryFailure {
    /// Concise sanitized reason used by retry updates and logs.
    pub(crate) fn reason(&self) -> String {
        match self {
            Self::Status { status, .. } => format!("HTTP {status}"),
            Self::Transport { reason } => reason.clone(),
            Self::Fatal { message } => message.clone(),
        }
    }

    /// True when another attempt is allowed to fix this failure.
    fn is_retryable(&self) -> bool {
        !matches!(self, Self::Fatal { .. })
    }

    /// Seconds requested by `Retry-After`, when the failure carried one.
    fn retry_after_secs(&self) -> Option<u64> {
        match self {
            Self::Status {
                retry_after_secs, ..
            } => *retry_after_secs,
            _ => None,
        }
    }

    /// Final error once the retry budget is spent, naming attempts and reason.
    fn exhausted_message(&self, attempts: u32) -> String {
        match self {
            Self::Status { status, detail, .. } if !detail.is_empty() => {
                format!("provider returned HTTP {status} after {attempts} attempts: {detail}")
            }
            Self::Status { status, .. } => {
                format!("provider returned HTTP {status} after {attempts} attempts")
            }
            Self::Transport { reason } => {
                format!("assistant request failed after {attempts} attempts: {reason}")
            }
            Self::Fatal { message } => message.clone(),
        }
    }
}

/// Parses a `Retry-After` header in seconds (HTTP dates are ignored).
pub(crate) fn retry_after_secs(response: &ureq::http::Response<ureq::Body>) -> Option<u64> {
    response
        .headers()
        .get("retry-after")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok())
}

/// Turns one ureq send result into success, a classified retry failure, or a
/// non-retryable response the caller still inspects for output-limit adaptation.
pub(crate) fn classify_response(
    result: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    detail: fn(&str) -> String,
) -> Result<ureq::http::Response<ureq::Body>, RetryFailure> {
    match result {
        Ok(response) => {
            let status = response.status().as_u16();
            if !response.status().is_success() && is_retryable_status(status) {
                let retry_after_secs = retry_after_secs(&response);
                // Drain the body so the connection can be reused; keep detail
                // for the exhaustion error once retries run out.
                let text = response.into_body().read_to_string().unwrap_or_default();
                Err(RetryFailure::Status {
                    status,
                    retry_after_secs,
                    detail: detail(&text),
                })
            } else {
                Ok(response)
            }
        }
        Err(error) => {
            let text = error.to_string();
            if is_retryable_transport(&text) {
                Err(RetryFailure::Transport {
                    reason: transport_reason(&text),
                })
            } else {
                Err(RetryFailure::Fatal {
                    message: format!("assistant request failed: {text}"),
                })
            }
        }
    }
}

/// Wraps the caller's retry observer for one logical model call.
pub(crate) struct RetryScope<'a> {
    out: &'a mut dyn FnMut(ProviderRetryUpdate),
    retries: u32,
}

impl<'a> RetryScope<'a> {
    /// Starts collecting retry waits for one logical call.
    pub(crate) fn new(out: &'a mut dyn FnMut(ProviderRetryUpdate)) -> Self {
        Self { out, retries: 0 }
    }

    /// Forwards one request-level wait and counts it; request-level resolved
    /// updates are suppressed so a stream retry followed by a fallback retry
    /// still produces one resolved event for the whole call.
    pub(crate) fn observe(&mut self, update: ProviderRetryUpdate) {
        match update {
            ProviderRetryUpdate::Retrying {
                attempt,
                max_attempts,
                delay_ms,
                reason,
            } => {
                self.retries += 1;
                (self.out)(ProviderRetryUpdate::Retrying {
                    attempt,
                    max_attempts,
                    delay_ms,
                    reason,
                });
            }
            ProviderRetryUpdate::Resolved { .. } => {}
        }
    }

    /// Emits the single resolved update when the logical call succeeded after
    /// at least one retry wait.
    pub(crate) fn finish(self, succeeded: bool) {
        if succeeded && self.retries > 0 {
            (self.out)(ProviderRetryUpdate::Resolved {
                retries: self.retries,
            });
        }
    }
}

/// Sleeps in short slices so a cancel stops a retry wait promptly.
///
/// Returns false when the token was cancelled before the full delay elapsed.
pub(crate) fn sleep_interruptible(cancel: &CancelToken, delay: Duration) -> bool {
    let deadline = Instant::now() + delay;
    loop {
        if cancel.is_cancelled() {
            return false;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return !cancel.is_cancelled();
        }
        std::thread::sleep(remaining.min(Duration::from_millis(25)));
    }
}

/// Runs one provider request with bounded retries, retry updates and cancel.
///
/// The closure is called once per attempt and must rebuild single-use requests.
/// A cancelled token stops before the first attempt, after any failed attempt,
/// and during every retry wait without extra requests.
pub(crate) fn send_with_retry<T>(
    policy: RetryPolicy,
    cancel: &CancelToken,
    on_retry: &mut dyn FnMut(ProviderRetryUpdate),
    mut attempt: impl FnMut() -> Result<T, RetryFailure>,
) -> Result<T, String> {
    let max_attempts = policy.max_attempts.max(1);
    let mut requests = 0u32;
    loop {
        if cancel.is_cancelled() {
            return Err(STREAM_CANCELLED_ERROR.to_owned());
        }
        requests += 1;
        match attempt() {
            Ok(value) => {
                if requests > 1 {
                    on_retry(ProviderRetryUpdate::Resolved {
                        retries: requests - 1,
                    });
                }
                return Ok(value);
            }
            Err(failure) => {
                if !failure.is_retryable() {
                    return Err(failure.reason());
                }
                if cancel.is_cancelled() {
                    return Err(STREAM_CANCELLED_ERROR.to_owned());
                }
                if requests >= max_attempts {
                    return Err(failure.exhausted_message(requests));
                }
                let retry_ordinal = requests;
                let delay = policy.delay(retry_ordinal - 1, failure.retry_after_secs());
                let reason = failure.reason();
                on_retry(ProviderRetryUpdate::Retrying {
                    attempt: retry_ordinal,
                    max_attempts,
                    delay_ms: delay.as_millis() as u64,
                    reason: reason.clone(),
                });
                eprintln!(
                    "assistant retry: attempt={retry_ordinal}/{max_attempts} reason={reason} delay_ms={}",
                    delay.as_millis()
                );
                if !sleep_interruptible(cancel, delay) {
                    return Err(STREAM_CANCELLED_ERROR.to_owned());
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "retry_tests.rs"]
mod tests;
