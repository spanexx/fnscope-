# PRD-TRD - step-limit watcher with autonomous continue and user Continue

## Problem

The built-in controller always stops at `max_steps = 24` and seals the scope
with `SealingReason::StepLimit`. Long but healthy work is cut off, and the UI
has no way to continue the same transcript: the user can only start over.
At the same time, blindly extending the loop forever would burn tokens, loop on
repeated failed calls, or be fooled by a biased classifier.

## Black-box modules (DAG)

```
fnscope-agent::controller::step_guard (pure policy facade)
        ^                         ^
        | report/decision         | trait StepLimitGuard
        |                         |
fnscope-server::agent::step_guard::classifier   watcher/registry (server)
        ^                                 ^
        |                                 | signal
fnscope-agent::controller::run_with_guard   routes::step_limit_routes
        |
ui/src/assistant/{stepLimitModel.ts, StepLimitNotice.tsx}
```

No module reaches into another's internals: the agent crate owns only pure
decisions; the server owns the LLM call, wait slots and route; the UI owns only
event projection and the Continue card.

## Module card: `controller/step_guard.rs` (pure policy)

- **Responsibility:** turn a bounded `StepLimitReport` into a `StepLimitDecision`.
- **Facade:** `StepLimitReport`, `StepLimitDecision`, `StepLimitGuard`,
  `parse_classifier_reply`, `build_report`, `deterministic_veto`,
  `enforce_decision`, `decision_label`, `decision_reason`,
  `DEFAULT_SOFT_CHUNK`, `DEFAULT_AUTO_CONTINUE_CAP`, `DEFAULT_HARD_STEP_CAP`.
- **Inputs:** completed steps, soft chunk, auto-continue count, recent tool
  signatures/outcomes, task list, last assistant text excerpt, elapsed ms,
  cancel flag, alternating threshold, classifier reply text.
- **Outputs:** `Continue { reason }`, `AskUser { reason }`,
  `Stop { reason }`; strict parser maps YES/JSON true to Continue, NO to AskUser,
  and malformed/empty to AskUser.
- **Errors:** no I/O errors; malformed classifier text is a decision, fail closed.
- **Side effects:** none (pure, no clock, no store, no network).
- **Non-goals:** calling the LLM, emitting UI events, mutating the transcript.
- **Guardrails:** cancel/hard cap -> Stop; duplicate streak >= 2, alternating
  signals, >= 4 consecutive failed calls or auto budget exhausted -> AskUser;
  `enforce_decision` re-applies every veto to whatever a guard returns.
- **Tests:** parser YES/NO/JSON/malformed; report derivation; vetoes and
  classifier-override rejection.

## Module card: `agent/step_guard/` (server watcher)

- **Responsibility:** implement `StepLimitGuard` for one built-in main turn.
- **Facade:** `StepLimitWatcher::new`, `watcher_for_turn`,
  `StepLimitRegistry::{global, arm, disarm, signal_matching, pending_len}`,
  `build_prompt`, `CLASSIFIER_SYSTEM`, `WaitKey`, `WaitSlot`, `WaitOutcome`.
- **Inputs:** `Arc<dyn AssistantBackend>`, optional `Tracer`, project key,
  session id, execution scope id, turn id, `StepLimitReport`.
- **Outputs:** decision; trace rows `step_limit.judge` (decision, trigger,
  reason, classifier raw excerpt, duration) and `step_limit.wait` (outcome).
- **Errors:** classifier backend error, empty/malformed reply, worker timeout
  (20 s default) -> `AskUser` fail closed; wait timeout (10 min) / cancel /
  displaced slot -> `wait_for_user` returns false and controller seals
  `StepLimit` (or `Cancelled` when the token is set).
- **Side effects:** one bounded classifier call on an isolated clone when the
  backend supports `classifier_backend()` (OpenAiAssistant does, so its shared
  `last_usage` slot is untouched); one in-memory wait slot; tracing only.
- **Non-goals:** constructing watchers for read-only/annotation/child scopes;
  restarting a transcript; writing the store besides traces.

## Module card: `routes/step_limit_routes.rs`

- **Responsibility:** HTTP facade for the Continue click.
- **Endpoint:** `POST /api/scopes/{id}/assistant/step-limit/continue`, optional
  JSON body `{ "scopeId": "s2", "turnId": "..." }`.
- **Outputs:** `200 {"ok":true,"continued":true,"scopeId":...,"turnId":...}`
  when one waiter was signalled; `404 {"error":"no paused step-limit wait..."}`
  when none is pending (including a second click after resume); unknown scope
  keeps the existing 404 error shape.
- **Non-goals:** persisting waits across restart, or auto-resuming a new ask.

## Module card: UI (`stepLimitModel.ts`, `StepLimitNotice.tsx`)

- **Responsibility:** project `StepLimitReached/Continued/Paused` events to one
  notice row and render the Continue card.
- **States:** review (subtle spinner notice), continued (subtle automatic/user
  notice), paused (non-error card with reason and Continue button; busy/disabled
  while posting, error on 404/409), stopped (honest hard-cap message with no
  Continue or misleading retry).
- **API:** `continueStepLimit(scopeId, executionScopeId)` in
  `orchestratorApi.ts` posts the route and throws on non-2xx.
- **Tests:** `ui/scripts/test-lib.mjs` projects all states, collapse behavior
  and source/API contract assertions.

## Controller loop behavior

- `controller::run` keeps the old behavior for tests/other callers; it delegates
  to `run_with_guard(..., None)`.
- With a guard, at `step > chunk_limit` the loop emits `StepLimitReached`
  (`decision: "review"`), calls `guard.judge`, enforces policy again, then:
  - Continue: increments auto count, extends `chunk_limit` by one soft chunk,
    emits `StepLimitContinued` (`automatic: true`), continues the same loop.
  - AskUser: emits `StepLimitPaused` with `decision: "ask_user"` and scope id,
    blocks in `wait_for_user`; on true extends the chunk and emits
    `StepLimitContinued` (`automatic: false`) on the same transcript; on
    cancel seals `Cancelled`; on timeout seals `StepLimit` with last text.
  - Stop: emits `StepLimitPaused` with `decision: "stop"` and seals `StepLimit`.
- Hard cap and auto cap are enforced by the controller via `enforce_decision`
  even if a guard misbehaves.

## Event vocabulary (additive)

- `StepLimitReached`: step, limit, softChunk, decision, reason, autoContinues,
  autoCap, hardLimit.
- `StepLimitContinued`: step, limit, softChunk, decision, reason, automatic,
  autoContinues, autoCap, hardLimit.
- `StepLimitPaused`: scopeId, step, limit, softChunk, decision, reason,
  autoContinues, autoCap, hardLimit.

All payload fields are camelCase and persisted like every other event.

## Acceptance

1. At step 24 with a watcher, YES from the classifier emits Continue and the
   loop reaches step 25+ in the same transcript/scope.
2. NO / malformed / timeout / error pauses the turn; the UI shows a non-error
   Continue card; clicking it resumes the same turn and the card resolves to
   continued; a second click returns 404 without side effects.
3. Hard cap 192, auto cap 3, cancel, duplicate/alternating/failing loops force
   AskUser or Stop and cannot be overridden by YES.
4. Child, annotation and read-only turns keep the legacy 24-step stop.
5. Existing controller tests and no-guard behavior remain green.
