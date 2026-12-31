# Step-limit watcher: black-box contract

The watcher turns a hard step stop into a review boundary without letting an
LLM or an unattended loop decide forever. It is split into three black boxes so
the architecture scales to other engines and scopes:

```
policy (pure)  <-  controller loop  ->  server watcher + wait registry  ->  UI notice
```

## Module boundary

1. **Pure policy** - `crates/fnscope-agent/src/controller/step_guard.rs`.
   Owns `StepLimitReport` and `StepLimitDecision::{Continue, AskUser, Stop}`,
   `parse_classifier_reply` and `enforce_decision`. It has no I/O, no clock and
   no knowledge of HTTP or UI. The `StepLimitGuard` trait is the only seam the
   controller knows: `judge(report)` and cancel-aware `wait_for_user(...)`.
2. **Controller loop** - `controller::run_with_guard`. At every soft chunk
   boundary it builds the report, emits review/continue/pause events, calls the
   guard and re-enforces deterministic caps. It never seals a paused turn just
   to restart it: `Continue` extends the same loop/transcript.
3. **Server watcher** - `fnscope-server::agent::step_guard`. Owns the LLM call
   (bounded prompt, bounded timeout), the trace rows, and the process-wide
   `StepLimitRegistry` of pause slots. `POST /api/scopes/{id}/assistant/step-limit/continue`
   signals exactly one slot.
4. **UI** - `stepLimitModel.ts` + `StepLimitNotice.tsx`. Projects events into
   one notice row: subtle review/continued lines, a non-error Continue card for
   paused turns, and an honest stopped card at the hard cap.

## Classifier contract

- Prompt: compact budget stats (steps, soft chunk, auto budget, hard cap),
  recent distinct tool signatures/outcomes, duplicate/alternating/failure
  signals, open tasks and a clipped last assistant text excerpt.
- Reply: strict `YES` or `NO` (optional `REASON:` line) or JSON `true`/`false`.
  Empty, malformed, failed or timed-out calls fail closed to `AskUser`.
- Usage isolation: `AssistantBackend::classifier_backend()` returns an isolated
  provider clone when available (the OpenAI-compatible backend does) so the
  main turn's usage slot and reasoning bookkeeping are not overwritten. Backends
  without isolation fall back to the shared instance; their `last_usage` slot
  can be overwritten, which is a known, documented limitation.
- The classifier is advisory: it can only choose between `Continue` and
  `AskUser` inside the guardrails.

## Loopholes and guardrails

| Loophole | Guardrail |
| --- | --- |
| Infinite auto loop / token burn | auto cap 3 chunks plus hard total cap 192 steps; user Continue also stops at the hard cap. |
| Biased or wrong classifier | deterministic vetoes (cancel, hard cap, duplicate streak >= 2, alternating calls, >= 4 consecutive failures, auto budget) run before and after the classifier. |
| Judge failure or hang | bounded 20 s worker call; errors/malformed/timeout -> `AskUser`; worker is abandoned and its result ignored. |
| Same-backend state pollution | isolated classifier backend clone; test proves main backend is not called and classifier clone is. |
| Stale UI / restart | paused event carries scopeId; missing waiter -> 404; duplicate click -> 404, no state change; in-memory waits do not survive restart and recovery seals the scope. |
| Concurrent turns/scopes | registry keys include project key, session id, execution scope id and turn id; signal removes and wakes one exact slot. |
| Cancel while waiting | Condvar wait checks the shared `CancelToken` every 50 ms; controller re-checks after wake and seals `Cancelled`. |
| User never clicks Continue | bounded 10 minute wait; timeout disarms the slot and seals `StepLimit` with last text. |
| Child/annotation/read-only scope pausing | server builds the watcher only for built-in main turns (`!annotation && !read_only && !scope_id.contains('.')`). |

## Scaling notes

- New engines can implement `StepLimitGuard` with their own classifier or
  deterministic policy without touching the UI or controller; the controller
  re-applies caps so a buggy guard cannot exceed them.
- New UI surfaces only need to render the three additive events; the pure
  `stepLimitModel` keeps projection testable without React.
- A persistent wait store could replace the in-memory registry behind the same
  `signal_matching` facade if paused turns ever need to survive restarts.
