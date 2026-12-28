# IMPL - turn cancellation and removed-project runs

## `crates/fnscope-agent`

- `controller/contract.rs`
  - New `CancelToken(Arc<AtomicBool>)` with `new`, `cancel`, `is_cancelled`, `same_as` and an
    explicit `Debug` that prints the boolean. `Clone`/`Default` share one flag.
  - `ControllerConfig` gains `cancel: CancelToken`; `Default` starts it uncancelled.
- `controller/mod.rs`
  - `CancelToken` is re-exported next to the other contracts.
  - `run` checks the token at the top of every step and before every tool call in a batch.
    On a cancelled token it returns `finish(interrupted(...))`, which emits
    `ScopeSealed { reason: "interrupted" }` and keeps the partial transcript and deferred calls.
  - `interrupted` is the single place that builds the cancelled outcome and its prose answer.
- `lib.rs` re-exports `CancelToken`.
- `controller/tests.rs` adds two tests: cancel before the first step (no model call) and cancel
  during the first model reply (the tool never runs, the seal reason is `interrupted`).

## `crates/fnscope-server`

- New `agent/runs.rs` (`AgentRuns`):
  - `begin(root, scope_id)` inserts a fresh token under `root + "\n" + scope_id` and cancels any
    previous token for that key.
  - `end(root, scope_id, token)` removes the entry only when it still holds that exact token.
  - `cancel_root(root)` cancels every entry for the root and returns the count.
  - `active_for_root(root)` counts live entries; a delete polls it.
  - Unit tests cover root isolation, foreign-token `end`, and scope-id reuse.
- `AppState` gains `runs: Arc<AgentRuns>`.
- `agent/run/mod.rs`
  - `TurnInput` gains `cancel`; `execute_scope` takes it, builds
    `ControllerConfig { cancel, ..Default::default() }` and hands a clone to `ChildHarness`.
  - `build_registry` passes the token to `ScanTool` and `GenerateTool`.
- `agent/run/child.rs`: `ChildHarness` holds the parent token and passes it to the child scope, so
  a cancelled parent stops its children at their next boundary.
- `agent/tools/workspace.rs`: `ScanTool` and `GenerateTool` refuse to write when the token is
  already cancelled, closing the window in which a tool that started before the cancel could
  re-register a forgotten project through `Store::upsert_graph`.
- `lib.rs`
  - `POST /api/scopes/{id}/assistant/cancel` (`cancel_scoped_assistant`) resolves the scope's
    canonical root and calls `runs.cancel_root`; the JSON body reports `{"ok":true,"cancelled":N}`.
  - The agent path in `answer_in_scope` registers the turn before `spawn_blocking(run_turn)` and
    retires it after the task returns, so an in-flight turn is reachable by the cancel route and
    by delete.
  - `remove_scope` cancels every turn for the root and waits (bounded, `DELETE_CANCEL_WAIT` = 5 s,
    50 ms polls) before `Store::forget`. A timed-out wait still deletes; the cancelled loop cannot
    start another tool.
  - Tests build the store-backed fixture state directly and assert the cancel count, the token
    state, and that the project row is gone after `remove_scope`.

## `ui/`

- `src/api.ts`: `cancelAssistantTurn(scope)` posts to `assistantUrl(scope) + '/cancel'` and
  returns the reported count; a compatibility scope returns 0 without a request.
- `src/assistant/AssistantProvider.tsx`:
  - `askScopeRef` remembers which scope the current request belongs to.
  - `cancelActiveTurn()` aborts the fetch *and* posts the cancel, clears the refs, bumps the
    generation and frees `busy`. It is used by `stop()`, by the project-switch effect, by
    `clearWorkingFocus()`, and before a new ask replaces an old request.
  - The ask `finally` clears `requestRef`/`askScopeRef` only when it still owns them.
- `src/assistant/LiveOperatorHud.tsx`: with no scope the composer is disabled with
  `Open a project first`, the floating card states that a project is required, and `send()` is a
  no-op.
- `ui/scripts/test-lib.mjs`: two tests cover the cancel route URL/method and the compatibility
  no-op.

## Deliberate limits

- A model or tool call already executing finishes; the token is observed at the next boundary.
  The contract and the UI copy say "stop", not "kill".
- The registry is in-process. A server restart drops every entry, which is correct because no
  loop survives the process.
- Nothing rolls back writes made before the cancel.

## Verification

`docs/features/turn-cancellation/VERIFY-turn-cancellation.md` records the commands and results;
`simulate.sh` proves the pure contract with stubs.

## Delivery notes

- **2026-12-27 (D-95):** Stop no longer discards the visible assistant output. The built-in
  controller's `cancelled` outcome now carries the last available reply/streamed/interim prose, and
  the OpenCode sidecar's cancelled finalization archives the partial `final_answer()` text while
  still skipping final reconciliation and `FinalReply`. The interrupted assistant message is
  therefore non-empty in the session archive and stays visible after the Stop rehydration. In
  `ui/src/assistant/session.ts`, `hydrateConversation` can retain empty interrupted rows while
  `fetchHydratedSession` fetches their scope events, and `pruneEmptyInterruptedTurns` drops only
  rows that still have no prose, actions, child scopes or trace events. Stop rehydration also
  keeps the live turns visible when the archive is still streaming after its bounded wait instead
  of replacing them with an empty streaming placeholder. Verified by
  `a_cancel_during_final_reply_seals_cancelled_and_keeps_partial_output`,
  `a_cancel_during_the_model_reply_stops_before_the_tool_runs`,
  `cancelled_turn_skips_finalization_and_final_reply_but_keeps_partial_output`, the hydration test
  `hydration keeps an in-progress streaming turn so pending approvals survive reload`, and the
  full `fnscope-agent` / `fnscope-server` / UI suites. Browser lane with a streaming mock LLM:
  partial output stayed visible while Stop waited for the in-flight model call, the turn-targeted
  cancel route returned 200, the archived interrupted turn kept the partial text, and console
  errors stayed empty.
- **Revert/undo tool writes remains deliberately out of scope.** The locked GRILL says a cancelled
  turn keeps what it already wrote; adding rollback needs a separate feature pack.
