# IMPL - step-limit watcher

## Files

- `crates/fnscope-agent/src/controller/step_guard.rs` - pure report, decisions,
  guard trait, parser, deterministic vetoes and unit tests.
- `crates/fnscope-agent/src/controller/mod.rs` - `pub mod step_guard`,
  re-exports, `run_with_guard` facade, soft-chunk boundary handling and new
  event emission; `run` still runs without a guard.
- `crates/fnscope-agent/src/controller/flow_call.rs` - extracted `flow.run`
  helper to keep the controller loop under the modularity cap.
- `crates/fnscope-agent/src/controller/step_guard_tests.rs` - fake-guard tests
  for auto continue, ask user/resume, timeout stop, stop decision, cancel while
  waiting and hard-cap enforcement.
- `crates/fnscope-agent/src/events.rs` - additive `StepLimitReached`,
  `StepLimitContinued`, `StepLimitPaused` variants and camelCase payloads.
- `crates/fnscope-server/src/agent/step_guard/{mod,classifier,registry,watcher,tests}.rs`
  - black-box server watcher, bounded classifier call, wait registry and tests.
- `crates/fnscope-server/src/routes/step_limit_routes.rs` - Continue route,
  registered in `routes/mod.rs` and merged in `orchestrator_routes::kernel_router`.
- `crates/fnscope-server/src/agent/run/mod.rs` - constructs `watcher_for_turn`
  for built-in main turns only and calls `controller::run_with_guard`.
- `crates/fnscope-server/src/assistant.rs` - `classifier_backend()` hook and
  isolated clone for `OpenAiAssistant` so classifier usage never overwrites the
  main turn's `last_usage` slot.
- `ui/src/assistant/stepLimitModel.ts` - pure event projection/headline model.
- `ui/src/assistant/StepLimitNotice.tsx` - review/continued/paused/stopped UI
  with busy-disabled Continue button and error line.
- `ui/src/assistant/{agentEvents.ts, AssistantStream.tsx, AssistantPanel.tsx, orchestratorApi.ts}`
  - collapse step-limit events into one row, pass project scope id, route the
  notice, add `continueStepLimit`.
- `ui/scripts/test-lib.mjs` - projection/collapse/source tests.
- `ui/dist/*` - rebuilt embedded assets.

## Decisions and guardrails

- Fail closed: empty/malformed/timed-out/failed classifier -> AskUser.
- Veto ordering: cancel -> hard cap -> duplicate/alternating/failing loop ->
  auto budget; enforced both in the server guard and again in the controller.
- Wait slot lifecycle: armed in `judge` before the paused event is emitted,
  signalled/removed atomically by registry, disarmed on wait return and drop.
- Classifier isolation: `classifier_backend()` returns a cloned provider with a
  fresh usage mutex; fallback backends share the instance (documented risk).
- Bounded classifier wait: worker thread + `recv_timeout`, abandoned on timeout
  so the UI cannot hang.
- Bounded user wait: 10 minute Condvar wait in 50 ms slices checking cancel.
- UI honesty: hard-cap stop renders "Continue is unavailable at the hard cap" and
  never offers a retry-from-scratch button.

## Non-goals

- No schema/store migration; events are append-only payloads.
- No change to OpenCode/external runtime loops; watcher is built-in only.
- No persistence of paused waits across restart.
