# Wave 4 - provider retry and empty-reply retries

Branch: `feature/builtin-parity-provider-retry` (stacked on Wave 3) · Commit `e3ed637`.

## Root cause

The built-in parity run sealed `error` after 18 steps because the provider returned an empty
answer a second time: the controller retried an empty reply only once per turn, and provider
HTTP failures (429/5xx/timeouts) had no retry at all - one bad response ended the turn.

## Change

- `assistant.rs`: `send_chat` posts one chat request and retries retryable statuses
  (`408, 409, 425, 429, 500, 502, 503, 504, 524`) and transport errors up to 4 attempts, with
  750 ms doubling backoff capped at 8 s, honoring a short `Retry-After`. All three call sites
  (plain answer, tool answer, stream) use it; the body is rebuilt per attempt.
- `controller/mod.rs`: empty replies now retry up to `MAX_EMPTY_REPLY_RETRIES = 3` instead of once.
- Contract §50 notes both bounds.

## OpenCode reference and surpass ledger

| Issue | OpenCode ref (v1.19.5) | Pattern adopted | How fnscope matches/beats |
| --- | --- | --- | --- |
| No provider backoff | `packages/opencode/src/session/retry.ts` (2 s base, x2, 25% jitter, 30 s cap, 5 retries, `Retry-After`); core `packages/llm/src/route/executor.ts` `retryStatusFailures` (MAX_RETRIES 2, 500 ms base, 10 s cap) | Classify, cap, exponential backoff, honor `Retry-After` | fnscope runs in-process, so the retry keeps the same turn and transcript; the delay is deliberately short and deterministic (no jitter) so a turn never stalls long |

## Gate

- `cargo test -p fnscope-agent --lib -- controller`: 32 passed (new cap test).
- `cargo test -p fnscope-server --lib -- assistant`: 50 passed (new classification/backoff test).
- `cargo fmt --all -- --check`: OK. `bash scripts/check-culture.sh`: `CULTURE_OK`.
- Full workspace gate: run on the stack top (`test-workspace-2.log`).
