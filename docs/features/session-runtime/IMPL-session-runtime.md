# IMPL — session-runtime

Pack: `session-runtime`
GRILL: `docs/features/session-runtime/GRILL-session-runtime.txt`
PRD-TRD: `docs/features/session-runtime/PRD-TRD-session-runtime.md`

## Phase 1 — Store schema 31 session inbox

- [x] Add schema 31 `session_inbox` table/indexes; bump store schema constant.
- [x] Add inbox record + CRUD/promote helpers and cascade/forget tests.

## Phase 2 — Server session module and pump

- [x] Add `crates/fnscope-server/src/session/` (key, inbox, snapshot, runtime/pump).
- [x] Move session snapshot/key helpers behind the module; add pending rows to
      `AssistantSessionResponse`.
- [x] Add inbox routes, pending pump with single-flight per session, steer
      priority + FIFO queue + cooperative cancel, restart resume, and
      `InboxChanged` SSE notification.
- [x] Keep direct assistant route 409 semantics; add integration tests for
      admission, FIFO, steer, cancel, restart and snapshot.

## Phase 3 — UI queue + steer visuals

- [x] Types/API for pending inputs and inbox routes; hydration carries pending.
- [x] Composer remains usable while busy; send queues; pending queue strip above
      composer with Steer/Remove and delivery badge.
- [x] UI helper/API tests and rebuilt `ui/dist`.

## Phase 4 — Docs, drift and verification

- [x] Update contract, drift and feature docs.
- [x] Run Rust/UI/culture tests and browser-lane queue/steer scenarios.

## Delivery notes

- Store schema 31 and session module verified by `cargo test -p fnscope-store --lib -- --test-threads=1`
  (103 passed) and `cargo test -p fnscope-server --lib -- --test-threads=1` (full suite rerun at delivery).
- Browser lane (fresh temp DB + loopback mock, built-in runtime):
  - queue while active (`Queued A`, `Queued B`, 200 `POST .../assistant/inbox`),
  - remove pending B (200 `.../cancel`, no model call),
  - reload hydration of pending rows from the session snapshot,
  - steer pending seq 2 ahead of queued seq 1 (200 `.../steer`; active turn sealed
    `interrupted` with only `Partial thought before steer. `; steered answer next;
    queued seq 1 auto-ran after),
  - pure FIFO auto-run (`SLOW_HOLD` then `Queued B`/`Queued C` completed in order),
  - console errors clean, no legacy `/assistant/cancel` calls.
- Browser verification exposed that a stalled built-in SSE read kept the active turn
  alive after steer; fixed via cancellable backend streaming + `FenceModel` worker
  (`fence_model_streaming_cancel_returns_partial_delta_without_waiting_for_provider`).
