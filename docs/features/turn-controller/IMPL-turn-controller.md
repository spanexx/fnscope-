# IMPL — turn-controller

Pack: `turn-controller`
GRILL: `docs/features/turn-controller/GRILL-turn-controller.txt`
PRD-TRD: `docs/features/turn-controller/PRD-TRD-turn-controller.md`

## Phase 1 — Store schema 30 and turn helpers

- [x] Add `TURN_SCHEMA_VERSION = 30`, `turns` table and indexes to store init.
- [x] Add `TurnRecord`, `create_turn`, `bind_turn`, `finish_turn`, `mark_turn_queued`,
      `mark_turn_running`, `mark_turn_cancelled`, `list_turns`, `turn_for_scope`,
      `interrupt_dangling_turns` helpers.
- [x] Migration test verifies schema 30 and turn CRUD/binding/cascade on project forget.
- [x] Existing store tests stay green.

## Phase 2 — TurnController module and AgentRuns integration

- [x] Add `agent/turns.rs`: per-conversation active map + FIFO queue + waiter +
      `CancelToken` + status snapshot + `TurnLease` Drop release.
- [x] Add `AgentRuns::register(root, scope_id, token)` while keeping `begin` for tests.
- [x] Add `crates/fnscope-server` unit tests for controller: one active per
      conversation, FIFO queue, human priority/preemption, queued cancellation, status,
      independent conversations, turn ids.
- [x] Add `crates/fnscope-server` unit test for `AgentRuns::register`.

## Phase 3 — Route assistant and watcher turns through controller

- [x] Replace `AssistantTurnGate` in `AppState`/tests with `TurnController`.
- [x] `answer_in_scope`: resolve conversation key, human preemption/queue semantics,
      bind turn after archive, use lease cancel token with `AgentRuns`, finish turn
      status, add `turnId` to response.
- [x] `run_watcher_wake`/`run_watcher_chat`: acquire queued watcher conversation lease,
      pass cancel token + turn id to watcher execution, finish lease, keep manual/chat
      semantics.
- [x] `dispatch_watcher_auto_continue`: acquire queued main-conversation lease, rebuild
      request after waiting, revalidate watcher profile/state/turn cap/prompt before
      running; record `human` stop on preemption, disabled/turn_limit stops on failed
      revalidation, `dispatch_failed` only for real route/model failure.
- [x] Bind stream scope turn id (`stream::bind_scope_turn`) and add `turnId` to
      `StreamEvent`; scope-event responses include `turnId` when known.
- [x] Add turn-targeted cancel route and assistant status route; update legacy cancel
      route to cancel queued/active turns while preserving returned count semantics.
- [x] Detach post-seal watcher wake cycles and serialize them per project so the main
      turn lease and assistant response complete before watcher wakes finish.

## Phase 4 — Tests for watcher collisions and cancellation

- [x] Integration test: two watcher auto-continues fire while main is occupied; both
      queue and subsequently run in order with watcher origin, no `dispatch_failed`.
- [x] Integration test: human turn while watcher auto-continue active + queued drops
      queued watcher turns, cancels active watcher, runs human, records `human` stops.
- [x] Integration test: queued watcher invalidated before dequeue (disabled) records
      disabled/blocked stop without model call.
- [x] Integration test: turn-targeted cancel cancels only target watcher turn; legacy
      cancel still cancels project runs; human-human overlap still 409 before archive.
- [x] Integration test: response/SSE frame/scope event expose the same turn id.

## Phase 5 — UI, contract, drift, verification

- [x] UI: add `turnId` / turn cancel / status API types and functions; AssistantProvider
      captures turnId from response/SSE and Stop targets it with fallback; update tests
      and rebuild `ui/dist`.
- [x] Update contract §28/§29/§30/§53 and drift log.
- [x] Run `cargo fmt --all -- --check`, store/server/lib tests, UI tests, UI check,
      culture gate; record real outputs in `.reports/goal-turn-controller.md`.
