# VERIFY - provider retry and live retry status

Status: Verified (Rust scope; orchestrator owns final workspace verification and surfaces)
Pack: provider-retry

## Automated checks run in WSL Debian (worktree)

| Check | Result |
| --- | --- |
| `cargo fmt --all` | pass, clean diff after format |
| `CARGO_BUILD_JOBS=2 cargo check -p fnscope-agent -p fnscope-server --tests` | pass (pre-existing warnings only) |
| `CARGO_BUILD_JOBS=2 cargo test -p fnscope-agent --lib -- --test-threads=1` | pass, 94 passed |
| `CARGO_BUILD_JOBS=2 cargo test -p fnscope-server --lib provider_retry -- --test-threads=1` | pass, 14 passed |
| `CARGO_BUILD_JOBS=2 cargo test -p fnscope-server --lib assistant::tests -- --test-threads=1` | pass, 41 passed |
| `CARGO_BUILD_JOBS=2 cargo test -p fnscope-server --lib agent::model::loop_tests -- --test-threads=1` | pass, 5 passed |
| `bash scripts/check-modularity.sh` | pass, MODULARITY_OK |
| `bash scripts/check-culture.sh` | pass, CULTURE_OK |

## Behavior verified by tests

- Retry policy schedule `1000/2000/4000/8000/16000/30000/30000` ms, Retry-After seconds cap at
  30 s, retryable statuses (408/409/425/429/500/502/503/504/524) and transports (connection
  refused/reset/aborted/timed out/DNS/EOF/network unreachable/broken pipe/TLS handshake), and
  conservative rejection of 400/401/403/404/413/422/501 and non-network errors.
- `send_with_retry`: success after retries emits `Retrying{attempt:1,...}`,
  `Retrying{attempt:2,...}`, `Resolved{retries:2}`; exhaustion stops at max attempts with
  `after N attempts` + reason and no resolved update; first-try success and fatal failures
  emit no retry update and do no sleep; no wait is scheduled once the budget is spent;
  pre-cancelled token makes zero attempts; cancel during a retry wait stops within the polling
  slice with no second request; `sleep_interruptible` returns false only on cancel.
- `RetryScope`: suppresses per-request resolved updates and emits one `Resolved{retries:2}`
  across a stream retry plus fallback retry; failed logical calls emit no resolved update.
- Event contract: `ProviderRetrying` payload has `attempt`, `maxAttempts`, `delayMs`,
  `reason`; `ProviderRetryResolved` has `retries`; `kind()` and `call_id()` behave; `payload()`
  strips `kind`.
- Controller: retry updates become `emit_live` `ProviderRetrying`/`ProviderRetryResolved`
  events in order after `ThoughtDelta`, and no retry event appears in the persisted emit path.
- `FenceModel`: retry updates cross the stream worker channel in order; the moved cancel test
  still returns partial output without waiting for a stalled provider.
- `StoreSink`: `ProviderRetrying`/`ProviderRetryResolved` broadcast on live bus with `seq: 0`
  and matching camelCase payload, and `list_agent_events` stays empty (including a direct
  `emit` call with a retry event).

## Modularity evidence

- New files: `assistant/retry.rs` 382 lines, `assistant/retry_tests.rs` 430 lines,
  `assistant/retry_stream.rs` 133 lines, `controller/model_step.rs` 61 lines (all <= 450).
- Debt ceilings tightened to exact current counts in `scripts/modularity-debt.txt`:
  `assistant.rs` 2948, `agent/model.rs` 1161, `controller/mod.rs` 808,
  `controller/tests.rs` 1529. No ceiling raised above main.

## Known gaps / follow-ups

- UI projection of `ProviderRetrying` / `ProviderRetryResolved` is a separate UI job; this
  pack only guarantees the event contract and transient broadcast.
- Persistent system service supervision/reconnection is the separate plan requested by the
  user; this pack keeps the per-turn retry bounded.
- Three-surface install/rebuild (browser, WSL CLI, Tauri desktop) and full workspace test
  suite are owned by the orchestrator; not run by this subagent job.
