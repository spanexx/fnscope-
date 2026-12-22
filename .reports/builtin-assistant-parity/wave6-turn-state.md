# Wave 6 - archived turn state seals the scope

Branch: `feature/builtin-parity-turn-state` (stacked on Wave 5). Source: Critic 3 P1-2.

## Root cause

`executionScopeEventMeta` and `deriveLiveStatus` decided "sealed" only from a `ScopeSealed`
event. Hydration restores `turn.status` (`streaming | awaiting_confirmation | complete |
interrupted`), and the startup sweep marks dangling streaming turns `interrupted`, but the UI
ignored that status. A crashed, killed or interrupted turn whose `ScopeSealed` row never
arrived therefore spun forever after reload (drawer `working`, HUD `Working`).

## Change

- `ui/src/assistant/scopes.ts`: new `isTurnTerminal(status)` (`complete` or `interrupted`);
  `executionScopeEventMeta(events, id, terminal = false)` treats a terminal archived turn as
  sealed even without the seal row.
- `ui/src/assistant/liveStatus.ts`: passes `isTurnTerminal(turn.status)` for its scope meta.
- Test: `an interrupted archived turn is sealed instead of spinning forever` in
  `ui/scripts/test-lib.mjs` (open without the flag, sealed with it, HUD sealed).

## OpenCode reference and surpass ledger

| Issue | OpenCode ref (v1.19.5) | Pattern adopted | How fnscope matches/beats |
| --- | --- | --- | --- |
| Interrupted turn spins after reload | `packages/core/src/session/runner/llm.ts` treats a settled attempt as terminal and the session message carries its own status; the UI derives from the message part state, not only from a live stream | Treat the archived status as authoritative for termination | fnscope keeps the event log as the primary trace but falls back to the archived status, so a missing seal frame can never leave a permanent spinner |

## Queued from the same critic (not fixed here)

- P1-1 Stop sets `busy` false before the turn actually stops (permission wait ignores
  cancel up to 600 s): queued with the cancel-aware approval wave.
- P2s: per-group spinner invariant, HUD attaching to old turns, sealed/approval
  contradictions, reload/export metadata losses, run-registry leak.

## Gate

- `npm --prefix ui test`: 190 -> 191 passed. `UI_CHECK_OK (180 source files)` after `bash ui/build.sh`.
- `bash scripts/check-culture.sh`: recorded with the commit.
