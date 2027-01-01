# IMPL — watcher coordination and liveness

Status: Implemented 2027-01-01 (schema 38); full integration gates/surfaces
recorded by the orchestrator.

## Delivered modules

| Step | Owner surface | Deliverable | Verification |
| --- | --- | --- | --- |
| W1 | `crates/fnscope-model/src/{watcher_intents,watcher_intent_parse,watcher_intent_tests}.rs` | `WatcherIntent`, `WatcherStateView`, `WatcherFreshness`, FNV fingerprints; target inference from finding keys, patch ids/titles and `patch N` ordinals; freeform prompt hash fallback. | `watcher_intent_tests`: shared patch key, flow priority, done/covered `Satisfied`, changed-plan `Stale`, freeform dedupe. |
| W2 | `crates/fnscope-store/src/store/{watcher_claim_types,watcher_claims}.rs`, `schema.sql` | Schema 38 `watcher_claims` table, active-intent unique index, atomic propose/schedule/dispatch-lease/heartbeat/complete/finish/expire/list methods with generation fencing. | Server `part29` board test (dedupe, one project lease, wrong-generation reject, restart expiry); store suite. |
| W3 | `crates/fnscope-server/src/watchers/coordination.rs` | Freshness adapter + claim metadata/intent conversion + owner label + stop reasons. | Model freshness tests + server integration tests. |
| W4 | `crates/fnscope-server/src/routes/{watcher_countdown_routes,watcher_dispatch_routes,watcher_dispatch_claims}.rs` | Final-seal scheduling sorts proposals by priority, dedupes intent owners, revalidates freshness before countdown, rechecks before/after queue wait, claims single project lease, heartbeats running turns, completes/fails fenced claims. | `part29`: flow+planning patch 3 dedupe, done-patch skip without model call; existing watcher suite (part12–18). |
| W5 | `crates/fnscope-server/src/watchers/presence.rs` + routes/actions | `CountdownClaim`/`ReadyClaim` payload, new stop reasons, claim cleanup on cancel/take-over/disable/reset/halt/human preempt, restart expiry in `AppState::new`. | Presence/part14/part15/part16 tests + new dedupe/stale tests. |
| W6 | `crates/fnscope-server/src/routes/watcher_board_routes.rs`, `app_state.rs`, `routing.rs` | `GET /api/scopes/{id}/watcher-board`; additive `claim` on watcher scope rows; startup expiry. | `part29` route assertion; contract §64. |
| W7 | `ui/src/watchers/{presentation,types}.ts` | `WatcherClaim` type, stop labels/tones for deduped/satisfied/stale/superseded/claim_lost/expired in existing sidebar/sticker/session notices. | `npm --prefix ui test` assertions. |
| W8 | docs | GRILL/PRD/IMPL/VERIFY pack, `docs/concepts/watcher-coordination.md`, contract §64, drift D-138 resolved. | `check-culture.sh`, `check-modularity.sh`. |

## Migration order

1. Land pure model + store + tests (no behavior change).
2. Introduce board/coordinator behind existing watcher route; migrate final
   seal scheduling and dispatch to it; remove direct per-watcher countdown
   scheduling in `wake_watchers_after_final`.
3. Keep `WatcherPresence` as the UI fast path and compatibility layer; add
   heartbeat/board fields additively.
4. Wire UI and browser evidence.
5. Run full local verification and all three surfaces.

## Non-goals in this pack

- No new watcher profiles, no LLM-judge escalation changes, no orchestrator
  dashboard.
- No persistent daemon process (see `docs/features/persistent-service/`).
- No automatic replay of prompts after restart.
- No change to read-only enforcement of watcher turns.

## Risks

- Schema migration must stay backward compatible and update schema version tests.
- Moving dispatch out of route file must preserve existing HTTP behavior,
  presence pause/resume, manual take-over and halt semantics.
- Heartbeat/TTL values must not expire while a legitimate model turn is running;
  the running turn itself renews the lease.
