# Wave 2 - thought-row lifecycle (no orphaned spinners)

Branch: `feature/builtin-parity-thought-lifecycle` (stacked on Wave 1) · Decision: A-7.
Operator addendum: 2026-12-21 screenshot of several earlier `Thought` rows still spinning
while later steps ran.

## Root cause (exact)

Two layers, both real:

1. **Backend emission:** when a provider reply came back empty, the controller retried once by
   `continue`-ing the step loop without emitting `ThoughtCompleted` for the failed step. That
   thought row stayed `working` for the rest of the turn.
2. **UI reducer:** `scopeEventSteps` only settled `working` rows at `ScopeSealed`. There was no
   implicit close when a later phase arrived, so any orphan (retry, provider gap, cancel) spun
   until the turn ended. In the sealed hotel-2 session 3 `ThoughtStarted` rows had no
   `ThoughtCompleted` and were only settled by the seal mapping.

## Change

- `ui/src/assistant/agentEvents.ts`: after mapping a whole event list, only the newest row may
  stay `working`; every earlier working row settles to `done` (and drops its `callId`). The seal
  mapping still closes the last one.
- `crates/fnscope-agent/src/controller/mod.rs`: the empty-reply retry emits
  `ThoughtCompleted` (summary "...empty reply; retrying once.") before continuing.
- Tests: `a later phase settles earlier thought rows even without their completion frame`
  (`ui/scripts/test-lib.mjs`); `an_empty_provider_reply_is_retried_once` now asserts the
  completion frame.

## OpenCode reference and surpass ledger

| Issue | OpenCode ref (v1.19.5) | Pattern adopted | How fnscope matches/beats |
| --- | --- | --- | --- |
| Orphaned reasoning row stays active | `packages/opencode/src/session/processor.ts` `finishReasoning` (207-213) sets `time.end` and removes the part from the active map; orphan deltas are dropped (294-295) | Each reasoning block is explicitly closed at its boundary, and a block is active only while it has no end time | fnscope closes explicitly on the retry path *and* enforces the invariant in the reducer, so a missing frame can never leave a spinner; OpenCode relies on the processor path only |

## Gate

- `npm --prefix ui test`: 190 passed (includes the new reducer test).
- `npm --prefix ui run check`: `UI_CHECK_OK (180 source files)` after `bash ui/build.sh`.
- `cargo test -p fnscope-agent --lib -- controller`: 31 passed.
- `cargo fmt --all -- --check`: OK. `bash scripts/check-culture.sh`: `CULTURE_OK`.
- Live mid-run probe (hotel-3, dev build): six samples during a multi-step turn; at most one
  `working` row in every sample, always the newest; zero after seal. A mid-run screenshot is
  captured on the stack-top verification run (the short schema runs finish too fast to frame).
