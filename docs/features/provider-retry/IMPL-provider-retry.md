# IMPL - provider retry and live retry status

Status: Implemented
Pack: provider-retry

## Files

### New

- `crates/fnscope-server/src/assistant/retry.rs` (382 lines): black-box retry module.
  Owns `PROVIDER_ATTEMPTS = 8`, `PROVIDER_BASE_DELAY_MS = 1000`,
  `PROVIDER_MAX_DELAY_MS = 30_000`, `RetryPolicy` + `Default`, `retry_delay`,
  `is_retryable_status`, `is_retryable_transport`, `transport_reason` (sanitized labels),
  `RetryFailure`, `retry_after_secs`, `classify_response` (ureq response + transport
  classification), `RetryScope`, `sleep_interruptible`, and `send_with_retry`.
- `crates/fnscope-server/src/assistant/retry_tests.rs` (430 lines): retry module unit tests
  declared through `#[cfg(test)] #[path = "retry_tests.rs"] mod tests;` in `retry.rs`.
- `crates/fnscope-server/src/assistant/retry_stream.rs` (133 lines): inherent helpers on
  `OpenAiAssistant` for observed legacy/native streaming, one fallback guard and one shared
  `RetryScope`; `reply_delta_text` selects reasoning over prose for the fallback delta.
- `crates/fnscope-agent/src/controller/model_step.rs` (61 lines): controller bridge that runs
  `AgentModel::complete_streaming` with `RefCell<&mut S>` sink sharing and emits
  `ThoughtDelta` / `ProviderRetrying` / `ProviderRetryResolved` through `emit_live`.
- `docs/features/provider-retry/*` and `docs/concepts/provider-retry.md`: this pack.

### Modified

- `crates/fnscope-agent/src/events.rs`: added `ProviderRetryUpdate` enum and additive
  `AgentEvent::ProviderRetrying { attempt, max_attempts -> maxAttempts, delay_ms -> delayMs,
  reason }` and `AgentEvent::ProviderRetryResolved { retries }`; updated `kind()`; tests added.
  `ProviderRetryUpdate` documents attempt semantics (1-based retry ordinal / failed request
  number, total budget including first request).
- `crates/fnscope-agent/src/lib.rs`: re-exports `ProviderRetryUpdate`.
- `crates/fnscope-agent/src/controller/contract.rs`: `AgentModel::complete_streaming` takes
  `on_retry: &mut dyn FnMut(ProviderRetryUpdate)`; default ignores it.
- `crates/fnscope-agent/src/controller/mod.rs`: replaced the inline streaming closure with
  `model_step::complete_streaming`; removed the overlapping sink/thought borrows. Ceiling
  tightened from 816 to 808.
- `crates/fnscope-agent/src/controller/tests.rs`: streaming fake accepts the new callback;
  removed one blank line to stay at the tightened 1529 ceiling.
- `crates/fnscope-agent/src/controller/recovery_tests.rs`: added
  `provider_retry_updates_become_transient_live_events` using a split live/persisted sink.
- `crates/fnscope-server/src/assistant.rs`: declares `mod retry; mod retry_stream;`; adds
  default observed streaming trait methods delegating to existing cancellable methods;
  `send_chat`/`post_chat`/`answer_with_messages_body`/`stream_with_tools`/
  `stream_with_messages` accept cancel + retry observer; `OpenAiAssistant` observed methods
  call `observed_tools_stream`/`observed_messages_stream`; legacy `answer`,
  `answer_with_tools*`, `answer_with_messages*` build a fresh non-cancelled token and no-op
  observer; removed old retry constants/helpers and moved their test into `retry_tests.rs`.
  Line count 2948 (manifest tightened from 3023).
- `crates/fnscope-server/src/agent/model.rs`: imports `ProviderRetryUpdate`; adds
  `ModelStreamEvent::Retry`; `complete_streaming` takes `on_retry`; worker uses observed
  methods and sends retry updates over the channel; controller loop forwards them through
  `on_retry` unless cancelled. Streaming cancel test moved to `model/loop_tests.rs` to make
  room; line count 1161 (manifest tightened from 1228).
- `crates/fnscope-server/src/agent/model/loop_tests.rs`: moved cancel-stream test (updated
  call signature) and added `fence_model_forwards_provider_retry_updates_from_the_stream_worker`.
- `crates/fnscope-server/src/agent/run/sink.rs`: added `is_live_only` and routes
  `ProviderRetrying`/`ProviderRetryResolved` to `stream::publish_transient` in both
  `emit_live` and `emit`; added `provider_retry_events_are_broadcast_live_but_not_persisted`.
- `scripts/modularity-debt.txt`: tightened `controller/mod.rs` 816 -> 808,
  `agent/model.rs` 1228 -> 1161, `assistant.rs` 3023 -> 2948 (all <= main ceilings).

## Behavioral notes

- `send_with_retry` calls the attempt closure once per request and rebuilds single-use ureq
  requests inside `send_chat`. On a retryable failure with budget left it emits one
  `Retrying` update, logs one retry line, sleeps via `sleep_interruptible`, then loops. On
  success after N-1 failed requests it emits `Resolved { retries: N-1 }`. On budget exhaustion
  it returns without scheduling a final wait or sleep.
- `classify_response` drains retryable-status bodies for connection reuse and keeps
  `provider_detail` for the exhaustion error; non-retryable non-2xx responses stay `Ok` for
  `post_chat` output-limit adaptation.
- `RetryScope` suppresses per-request `Resolved` updates and emits one final `Resolved` with
  the total count only when the logical streaming call (including fallback) succeeds.
- `FenceModel` runs blocking provider I/O on the existing worker thread; retry callbacks are
  forwarded as channel events in FIFO order before `Done`, so the controller thread remains
  the only caller of `EventSink` and `on_retry`.
- No UI, drift, ledger, or shared feature-pack files were edited. UI projection of the new
  events is a separate job.

## Checks

Run from the worktree in WSL Debian (shared target jobs kept to 2):

- `cargo fmt --all`
- `CARGO_BUILD_JOBS=2 cargo check -p fnscope-agent -p fnscope-server --tests`
- `CARGO_BUILD_JOBS=2 cargo test -p fnscope-agent --lib -- --test-threads=1` (94 passed)
- `CARGO_BUILD_JOBS=2 cargo test -p fnscope-server --lib provider_retry -- --test-threads=1`
  (14 passed)
- `CARGO_BUILD_JOBS=2 cargo test -p fnscope-server --lib assistant::tests -- --test-threads=1`
  (41 passed)
- `CARGO_BUILD_JOBS=2 cargo test -p fnscope-server --lib agent::model::loop_tests -- --test-threads=1`
  (5 passed)
- `bash scripts/check-modularity.sh`
- `bash scripts/check-culture.sh`
