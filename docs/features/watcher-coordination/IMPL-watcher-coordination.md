# IMPL — watcher coordination and liveness

Status: Planned; no code is claimed complete by this document.

## Work breakdown

| Step | Owner surface | Deliverable | Verification |
| --- | --- | --- | --- |
| W1 | `crates/fnscope-model` | Pure `WatcherIntent`/target extraction + fingerprint types; deterministic parsing of finding keys and optional verdict `target` JSON. | Unit tests: same patch from two prompts yields one key; done/covered => `Satisfied`; changed plan => `Stale`. |
| W2 | `crates/fnscope-store` | Schema bump with `watcher_claims`; atomic propose/schedule/heartbeat/claim/complete/supersede/expire methods; fencing tests. | Store tests: concurrent proposal, TTL expiry, lost generation, restart sweep. |
| W3 | `crates/fnscope-server/src/watchers/board.rs` | `WatcherBoard` facade + `WatcherStateView` adapter (goal/plan snapshot fingerprint). | Fault-injection tests with injected clock. |
| W4 | `crates/fnscope-server/src/watchers/coordinator.rs` | Move auto-continue scheduling/dispatch out of `watcher_countdown_routes.rs` into coordinator; countdown ticks consult board; coalesce prompts; attach turn id. | Integration tests with fake watcher engine + fake dispatcher: dedupe, stale cancel, single running turn, halt veto, turn cap. |
| W5 | `crates/fnscope-server/src/watchers/presence.rs` | Heartbeat map, new stop reasons, board snapshot projection. | Presence tests. |
| W6 | `crates/fnscope-server/src/routes/` | `GET .../watcher-board`; additive fields on watcher views; dispatch route keeps working. | Route tests / contract update. |
| W7 | `ui/src/watchers/` | Presence badge + claim owner/deduped/stale notices in supervisor strip and pending prompt card; tests for pure presentation helpers. | UI tests + browser check. |
| W8 | docs | `docs/concepts/watcher-coordination.md`, contract update, drift entry, ledger. | `check-culture.sh`, `check-modularity.sh`. |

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
