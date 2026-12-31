# Provider retry

Provider retry keeps one built-in assistant model call alive through transient network and
provider failures, reports the wait to the UI, stops promptly on cancel, and never persists
transient retry status as transcript truth. This concept doc describes the black-box module
boundaries, dependency direction, public contract and scaling notes for a future persistent
system service.

## Black-box module boundaries

Each module owns one job and exposes a narrow facade:

- `crates/fnscope-server/src/assistant/retry.rs` — **retry policy and runner**.
  Owns the default policy (`PROVIDER_ATTEMPTS = 8` total requests, `PROVIDER_BASE_DELAY_MS =
  1000`, `PROVIDER_MAX_DELAY_MS = 30_000`), `RetryPolicy::delay` (exponential doubling capped,
  numeric `Retry-After` capped), `is_retryable_status`, `is_retryable_transport`,
  `transport_reason` (short sanitized label such as `connection refused`), `RetryFailure`,
  `classify_response` (ureq response/transport classification), `retry_after_secs`,
  `sleep_interruptible`, `send_with_retry`, and `RetryScope` (logical-call retry aggregation).
  It depends only on `fnscope_agent::{CancelToken, ProviderRetryUpdate}`, `ureq` and std.
- `crates/fnscope-server/src/assistant/retry_stream.rs` — **observed streaming orchestration**.
  Inherent helpers on `OpenAiAssistant` run one streaming request with one non-streaming
  fallback guard and a single `RetryScope`; it delegates classification/backoff to `retry`.
- `crates/fnscope-server/src/assistant.rs` — **backend facade**.
  `AssistantBackend` keeps existing methods and adds default observed streaming methods
  (`answer_with_tools_streaming_with_images_observed`,
  `answer_with_messages_streaming_observed`) that delegate to the cancellable methods.
  `OpenAiAssistant::send_chat`/`post_chat` accept a cancel token and retry observer; legacy
  `answer`/`answer_with_tools*`/`answer_with_messages*` pass a fresh non-cancelled token and a
  no-op observer. This module owns HTTP request construction and response parsing only.
- `crates/fnscope-agent/src/events.rs` — **event contract**.
  Owns `ProviderRetryUpdate` and the `AgentEvent::ProviderRetrying` /
  `AgentEvent::ProviderRetryResolved` variants, utility methods `kind()`/`payload()`/`call_id()`,
  and their JSON shape. The agent crate has no network or server dependency.
- `crates/fnscope-agent/src/controller/contract.rs` — **controller ports**.
  `AgentModel::complete_streaming` accepts an additive retry observer callback; the default
  ignores it. `EventSink::emit_live` is the transient broadcast port.
- `crates/fnscope-agent/src/controller/model_step.rs` — **controller streaming bridge**.
  Shares one `&mut S` event sink through `RefCell` so `on_delta` and `on_retry` can both call
  `emit_live` without overlapping mutable borrows, and maps `ProviderRetryUpdate` to
  `AgentEvent`.
- `crates/fnscope-server/src/agent/model.rs` — **model adapter**.
  `FenceModel::complete_streaming` runs blocking provider I/O on a worker thread and carries
  `Delta`, `Retry` and `Done` messages over one `mpsc` channel so callbacks run on the
  controller thread in order.
- `crates/fnscope-server/src/agent/run/sink.rs` — **persistence/broadcast sink**.
  `StoreSink` persists durable events then publishes; retry events and `ThoughtDelta` are
  broadcast transiently with `seq: 0` and never written to `agent_events`.

## Dependency direction

```
fnscope-agent::events  (ProviderRetryUpdate, AgentEvent, JSON contract)
      ^                                  ^
      |                                  |
assistant::retry                  controller::model_step
(policy, classify,                (RefCell sink bridge, emit_live)
 sleep, send_with_retry,                 ^
 RetryScope)                             |
      ^                            agent::model::FenceModel
      |                            (worker mpsc: Delta | Retry | Done)
assistant::retry_stream                  ^
(stream + fallback,                      |
 one RetryScope)                    controller::run
      ^
assistant.rs OpenAiAssistant
(HTTP request build, AssistantBackend)
      |
      v
ureq / provider HTTP
```

- Dependencies point inward toward `fnscope-agent`; the agent crate never imports server,
  `ureq`, SQLite or UI code.
- `assistant::retry` depends only on the cancel token and retry update types, so it can be
  reused by another transport or a future background service without pulling in the
  controller.
- `assistant::retry_stream` is the only place that knows about the fallback rule.
- `StoreSink` is the only place that decides persistence; policy code never writes events.

## Public contract

### Retry update enum (`fnscope_agent`)

```rust
pub enum ProviderRetryUpdate {
    Retrying {
        attempt: u32,        // 1-based retry ordinal = failed request number
        max_attempts: u32,   // total requests allowed including the first
        delay_ms: u64,       // scheduled wait before the next request
        reason: String,      // concise sanitized reason, e.g. "HTTP 503"
    },
    Resolved {
        retries: u32,        // total retry waits for the logical model call
    },
}
```

`attempt` ranges `1..=max_attempts` in the scheduled event (a retry is only scheduled while
`attempt < max_attempts`, so emitted `Retrying.attempt <= max_attempts - 1`). `Resolved` is
emitted only when at least one retry wait preceded success; a first-attempt success emits
nothing.

### Live event JSON

Stream frames are tagged by `kind` and carry camelCase payload fields; `payload()` strips the
`kind` tag for durable rows, and transient frames use `seq: 0`, `callId: null`.

```json
{
  "kind": "ProviderRetrying",
  "seq": 0,
  "callId": null,
  "payload": {
    "attempt": 2,
    "maxAttempts": 8,
    "delayMs": 4000,
    "reason": "HTTP 503"
  }
}
```

```json
{
  "kind": "ProviderRetryResolved",
  "seq": 0,
  "callId": null,
  "payload": { "retries": 2 }
}
```

Both kinds are live-only. `StoreSink::emit_live` and `StoreSink::emit` route them to
`stream::publish_transient` and never create an `agent_events` row.

### Policy and error contract

- Retryable statuses: `408 409 425 429 500 502 503 504 524`.
- Non-retryable 4xx (including 400, 401, 403, 404, 413, 422, 501) return immediately.
- Backoff order for retries 0..: `1000, 2000, 4000, 8000, 16000, 30000, 30000` ms.
- Numeric `Retry-After` seconds win, capped at 30 s. No jitter is applied.
- Exhaustion returns `provider returned HTTP <status> after <n> attempts[: detail]` or
  `assistant request failed after <n> attempts: <reason>`.
- Cancellation returns `assistant turn cancelled`; the token is checked before an attempt,
  after a failed attempt and every 25 ms during a wait. No request runs after cancel.
- Legacy safe calls: `answer`, `answer_with_tools*`, `answer_with_messages*` create a fresh
  non-cancelled `CancelToken` and a no-op retry observer.
- Default trait methods keep fakes compiling: observed streaming methods delegate to
  `answer_with_tools_streaming_with_images_cancellable` /
  `answer_with_messages_streaming_cancellable`.

### Streaming fallback contract

A stream failure falls back once to non-streaming only when all hold: not cancelled, zero
non-empty deltas were forwarded, and the error does not contain `empty answer`. The fallback
request uses the same retry runner and observer through the shared `RetryScope`, which emits
one `ProviderRetryResolved { retries: total }` for the logical call and suppresses per-request
resolved updates. Retry happens only inside the model HTTP request layer; tool calls are never
re-executed.

## Loopholes and guards

| Loophole | Guard |
| --- | --- |
| Duplicate billing when a response is lost after the provider processed it | Bounded at 8 attempts per request; at most one fallback per step (worst case 16 requests); no fallback after any visible delta |
| Auth/bad-request 4xx retried pointlessly | Non-retryable classification fails on first attempt with no sleep |
| Long outage waits forever | 8 attempts with 30 s cap and request timeouts; clear exhaustion error |
| Cancel during retry sleep still waits | `sleep_interruptible` polls every 25 ms; checks around attempts |
| Fallback duplicates retry status or requests | `RetryScope` consolidates one Resolved; fallback requires zero deltas and not cancelled/empty answer |
| Retry re-executes non-idempotent tools | Retry wraps only the HTTP model request; controller tool dispatch unchanged |
| Retry row pollutes transcript after reconnect | Events are transient live-only, seq 0, never stored; durable turn events clear UI state |

### UI projection

`ui/src/assistant/providerRetry.ts` projects the live event payloads into a
`ProviderRetryView`; `agentEvents.ts` merges them into one `provider-retry`
timeline row; `ProviderRetryNotice.tsx` renders the waiting spinner/attempt line
or resolved marker; `turnMerge.ts` keeps the transient frames live alongside
`ThoughtDelta`. No retry row is persisted and scope refresh drops it with the
transient buffer.

## Scaling notes for a persistent system service

A future service that runs assistant turns in the background can reuse these modules without
changing the controller contract:

- `RetryPolicy` is a plain value type; expose it through service config (env/profile/settings)
  and pass it into `send_with_retry` instead of hardcoding `Default` in `send_chat`. Adaptive
  jitter and per-provider caps belong in `RetryPolicy::delay`.
- Inject the retry observer at the service boundary: the current `EventSink` path is one
  observer; a background worker can write attempt/state to its durable job record and publish
  live events to connected clients. Keep retry status separate from the durable transcript
  unless the service needs crash-recovery of the UI indicator, in which case persist a single
  job-level `retrying` snapshot keyed by request id rather than every attempt row.
- Add provider idempotency keys (where supported) per logical model request so a lost
  response cannot double-bill. Without provider support, keep the bounded budget and expose
  attempt counts as metrics.
- Wire `CancelToken` to durable job cancellation/lease revocation so Stop, project deletion,
  service shutdown and reconnect can cancel a sleeping retry within one poll slice.
- The transient `ProviderRetrying`/`ProviderRetryResolved` frames are seq 0 and lost on
  disconnect. A persistent service should expose the current retry state on reconnect (for
  example in a turn/job snapshot endpoint) instead of relying on event replay, and should let
  a long outage outlive one turn's 8-attempt budget by re-queuing the job with service-level
  backoff rather than raising the per-request ceiling.
- Keep the request layer idempotent-only for tools: a retried or resumed model call must not
  replay already-dispatched side effects; persist step/tool checkpoint state in the job store.
- Emit structured metrics from the retry line (`attempt`, `max_attempts`, `reason`,
  `delay_ms`, provider/model, turn id) so the service can alert on outage rates while keeping
  logs concise and sanitized.
