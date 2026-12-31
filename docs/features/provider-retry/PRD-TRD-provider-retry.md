# PRD-TRD - provider retry and live retry status

Status: Locked
Pack: provider-retry
Owner: orchestrator

## Problem

When the network drops, the built-in assistant failed with a dead stop while the user saw no
attempt or reason. `OpenAiAssistant::send_chat` retried transient failures up to 4 attempts
with a blocking `std::thread::sleep`, logged only to stderr, ignored cancellation during the
wait, and emitted no retry state to the UI. Streaming requests had a one-shot fallback to
non-streaming, but the fallback did not report retries either.

## Goals

- Keep the assistant alive through short outages with a bounded, deterministic retry policy.
- Show the user what is happening: retry attempt, budget, wait and concise reason, then a
  resolved signal when a later request succeeds.
- Let Stop cancel a retry wait promptly and never issue another request after cancellation.
- Preserve streaming, the stream-to-non-streaming fallback, and legacy answer callers.
- Keep retry events live-only so the durable event log stays transcript truth.
- Never re-execute tool calls because of a network retry.

## Non-goals

- Persistent background service or underground daemon behavior (separate plan).
- UI rendering changes (separate UI job).
- Provider-side idempotency keys, jitter or configurable per-profile retry settings.

## Requirements

### R1 - Retry policy

- Default policy: `max_attempts = 8` total requests including the first, `base_delay_ms =
  1000`, `max_delay_ms = 30_000`. Delays double per retry (`1s, 2s, 4s, 8s, 16s, 30s, 30s`).
- A numeric `Retry-After` header wins and is capped at `max_delay_ms`; HTTP dates are ignored.
- Retryable HTTP statuses: `408`, `409`, `425`, `429`, `500`, `502`, `503`, `504`, `524`.
- Retryable transport errors (case-insensitive match): connection refused, reset, aborted,
  timed out/timeout, host not found/DNS/lookup/resolve failure, unexpected EOF / end of file,
  closed before message completed, network unreachable, no route to host, broken pipe, TLS
  handshake/TLS alert, connection failed/connect error, temporarily unavailable, would block,
  try again.
- Non-retryable statuses (400, 401, 403, 404, 413, 422, 501, etc.) and non-retryable transport
  errors (bad URI, permission denied, invalid proxy URL, invalid header) fail on the first
  attempt with no sleep.
- Exhaustion error includes the attempt count and concise reason, e.g.
  `provider returned HTTP 503 after 8 attempts: upstream unavailable` or
  `assistant request failed after 8 attempts: connection refused`.
- Each scheduled wait logs:
  `assistant retry: attempt={retry_ordinal}/{max_attempts} reason={reason} delay_ms={ms}`.

### R2 - Retry event contract

`fnscope_agent::ProviderRetryUpdate` (re-exported from the crate root):

```rust
pub enum ProviderRetryUpdate {
    Retrying { attempt: u32, max_attempts: u32, delay_ms: u64, reason: String },
    Resolved { retries: u32 },
}
```

Agent events (PascalCase `kind`, camelCase payload; `payload()` removes `kind`):

| Kind | Payload JSON | Meaning |
| --- | --- | --- |
| `ProviderRetrying` | `{"attempt":2,"maxAttempts":8,"delayMs":4000,"reason":"HTTP 503"}` | A retry wait is scheduled. `attempt` is the 1-based retry ordinal, equal to the failed request number; `maxAttempts` is the total request budget including the first request, so `attempt` ranges `1..maxAttempts`. `reason` is concise and sanitized. |
| `ProviderRetryResolved` | `{"retries":2}` | The logical model call succeeded after prior retries; `retries` is the total number of waits for that call, including a stream fallback. |

- `call_id()` is `None` for both events.
- Both events are live-only: broadcast with `seq: 0` and never inserted into `agent_events`.
- A first-attempt success emits no retry events.
- `StoreSink::emit_live` broadcasts `ThoughtDelta`, `ProviderRetrying` and
  `ProviderRetryResolved` transiently; `StoreSink::emit` routes the two retry events to the
  same transient path so a direct call cannot persist them.

### R3 - Cancellation

- `CancelToken` is checked before every attempt, after every failed attempt, and every 25 ms
  during a retry wait (`sleep_interruptible`).
- A cancelled turn returns `assistant turn cancelled` (`STREAM_CANCELLED_ERROR`) and never
  starts another request.
- An already-cancelled token makes zero attempts and emits no retry event.
- Cancel during a wait returns within the polling slice, not after the full delay.

### R4 - Streaming and fallback

- Observed streaming methods exist for both legacy prompt tools and native messages:
  `AssistantBackend::answer_with_tools_streaming_with_images_observed` and
  `AssistantBackend::answer_with_messages_streaming_observed`. Defaults delegate to the
  existing cancellable methods and ignore the retry observer so fakes keep compiling.
- `OpenAiAssistant` implements both observed methods through `assistant::retry_stream`.
  Stream requests and the fallback non-streaming request use the same retry runner and the
  same observer.
- Fallback to non-streaming runs at most once when the stream produced zero non-empty deltas,
  the turn is not cancelled, and the error does not contain `empty answer`. Any visible delta
  suppresses fallback.
- `RetryScope` counts `Retrying` updates across stream and fallback, suppresses per-request
  `Resolved` updates, and emits exactly one `Resolved { retries: total }` when the logical
  call succeeds after retries. Failure emits no `Resolved`.
- Legacy cancellable methods delegate to the observed methods with a no-op observer. Legacy
  `answer`/`answer_with_tools`/non-streaming callers use a fresh non-cancelled token and a
  no-op observer.

### R5 - Model and controller plumbing

- `AgentModel::complete_streaming` takes an additive
  `on_retry: &mut dyn FnMut(ProviderRetryUpdate)` parameter; the default ignores it.
- `FenceModel` forwards retry updates from its stream worker thread through the existing
  `mpsc` channel (`ModelStreamEvent::Retry`) and invokes `on_retry` on the controller thread.
- The controller bridges `on_delta` and `on_retry` through `controller::model_step`, which
  shares one sink handle via `RefCell<&mut S>` so both callbacks call `emit_live` without
  overlapping mutable borrows. `ProviderRetrying`/`ProviderRetryResolved` are mapped 1:1 from
  the update enum.

### R6 - Modularity and legacy compatibility

- Retry policy/runner lives only in `crates/fnscope-server/src/assistant/retry.rs`; streaming
  fallback orchestration lives in `assistant/retry_stream.rs`; controller bridge lives in
  `crates/fnscope-agent/src/controller/model_step.rs`.
- Each new file is <= 450 lines. Debt-listed files only shrink and
  `scripts/modularity-debt.txt` records the exact new line counts.
- Existing contract names and event JSON stay stable; only additive variants/methods/fields.

## Technical design

### Module boundaries and dependency direction

```
fnscope-agent::events (ProviderRetryUpdate, AgentEvent variants)
        ^                         ^
        |                         |
assistant::retry            controller::model_step
(policy, classify,          (maps updates to emit_live)
 send_with_retry,                 ^
 RetryScope, sleep)              |
        ^                   agent::model::FenceModel
        |                   (channel: Delta | Retry | Done)
assistant::retry_stream          ^
(stream + fallback,              |
 one RetryScope)            controller::run
        ^
assistant.rs OpenAiAssistant (send_chat/post_chat, AssistantBackend)
```

- `assistant::retry` depends only on `fnscope_agent::{CancelToken, ProviderRetryUpdate}` and
  `ureq` response classification; it knows nothing about controllers, SQLite or SSE.
- `assistant::retry_stream` is an inherent helper module for `OpenAiAssistant`; it depends on
  `retry::RetryScope` and the private request methods in `assistant.rs`.
- `FenceModel` depends on the additive observed trait methods; `controller::model_step`
  depends on `AgentModel`, `EventSink` and event types.
- `fnscope-agent` never depends on `fnscope-server`; no provider/network code enters it.

### Error handling and fail-closed behavior

- `RetryFailure::{Status, Transport, Fatal}` classifies each attempt. `Fatal` returns its
  message immediately. Exhaustion returns the attempts + reason message from the runner.
- Non-retryable non-2xx responses still return `Ok(response)` from `send_chat` so `post_chat`
  can adapt the output-token limit or surface the provider's message unchanged.
- Retry events are live-only. If the live bus drops a frame, no durable row is created; the
  next durable event (ThoughtCompleted, ActionFailed or FinalReply) ends the UI retry state.

### Loopholes and guards

- Lost response after provider processed the request can duplicate billing: bounded by 8
  attempts per request and one fallback per step (<= 16 requests); no fallback after any
  visible delta.
- Auth/bad-request 4xx never retried.
- Long outage eventually exhausts the bounded budget and surfaces a clear error.
- Cancel during sleep returns promptly and does not issue another request.
- Fallback after stream retries shares one logical scope so only one Resolved is emitted.
- Non-idempotent tools are never re-executed; retry is only inside the model HTTP call.

## Acceptance tests

- Retry module unit tests: default schedule/cap, Retry-After cap, status/transport
  classification, success-after-retries callback sequence, Retry-After scheduled wait,
  first-try silence, exhaustion attempts+reason and callback count, no sleep at budget end,
  fatal no-retry, cancel during sleep, pre-cancelled token, interruptible sleep, RetryScope
  single-resolved across fallback.
- `fnscope-agent` events test: `ProviderRetrying`/`ProviderRetryResolved` kind, payload
  camelCase (`maxAttempts`, `delayMs`, `retries`), call_id None, no `kind` in payload.
- Controller test: retry updates are emitted through `emit_live` in order and never persisted.
- `FenceModel` test: retry updates cross the worker channel in order; moved cancel-stream test
  still returns partial output promptly.
- `StoreSink` test: both retry events broadcast with `seq: 0` on live bus and create zero DB
  rows, including a direct `emit` call.
