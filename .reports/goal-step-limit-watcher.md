# Goal ledger - step-limit watcher

## Goal

Replace the hard 24-step stop with a black-box step-limit watcher: an LLM
yes/no progress classifier at soft chunk boundaries, automatic continuation on
YES, pause with a visible Continue button on NO (same transcript, no fresh ask),
deterministic loophole guardrails, and black-box module/skill documentation.

## Iteration 1 - design and implementation

- **Outcome:** implemented pure policy, controller soft-chunk integration,
  server watcher/registry/route, UI projection/notice Continue card and docs.
- **Decisions:**
  - Pure `StepLimitGuard` seam with `judge` and cancel-aware `wait_for_user`.
  - Auto budget 3 chunks, hard cap 192 total steps, enforced in both server
    guard and controller (`enforce_decision`).
  - Strict YES/NO or JSON boolean parser; malformed/empty/timeout/error fail
    closed to AskUser.
  - Wait slots keyed by project + session + scope + turn; signal removes one
    exact slot; 404 when none; 10-minute bounded wait; cancel-aware 50 ms slices.
  - Watcher only for built-in main turns; read-only/annotation/child scopes keep
    the legacy loop.
  - Isolated `classifier_backend()` clone for OpenAiAssistant avoids overwriting
    the shared usage slot; fallback shared-instance limitation documented.
  - UI collapses step-limit events into one row; paused -> continued on resume;
    hard cap shows an honest unavailable message without retry-from-scratch.

## Loopholes found and guardrails implemented

- Infinite auto loop / token burn -> auto cap 3 + hard cap 192 + cancel check.
- Biased/incorrect classifier -> deterministic vetoes override YES.
- Judge failure/hang -> bounded 20 s worker + fail closed to AskUser.
- Same-backend usage pollution -> isolated classifier clone (main backend
  untouched) with documented fallback limitation.
- Stale UI/restart -> scopeId in event, 404 when no waiter, in-memory waits lost
  on restart and recovery seals interrupted scope.
- Concurrent turns/scopes -> composite registry key and pointer-checked disarm.
- Cancel while waiting -> cancel-aware wait and post-wake `Cancelled` seal.
- User never clicks Continue -> 10-minute timeout disarms and seals `StepLimit`.
- Deterministic loop/repeat/no-progress -> duplicate streak >= 2, alternating
  tail, or >= 4 consecutive failures force AskUser instead of auto-continue.

## Evidence

- `cargo fmt --all` + `cargo fmt --all -- --check` -> clean.
- `cargo check -p fnscope-agent -p fnscope-server --tests` -> EXIT=0.
- `cargo test -p fnscope-agent controller -- --test-threads=1` -> 58 passed.
- `cargo test -p fnscope-server step_guard -- --test-threads=1` -> 9 passed.
- `npm --prefix ui test` -> 285 passed, 0 failed.
- `bash ui/build.sh` -> dist assets rebuilt; `npm --prefix ui run check` ->
  `UI_CHECK_OK (347 source files)`.
- `bash scripts/check-modularity.sh` -> `MODULARITY_OK: scanned 896 files, 58 debt entries`.
- `bash scripts/check-culture.sh` -> `CULTURE_OK`.
- Removed temporary `ui/node_modules` symlink after checks; no trackers left.
