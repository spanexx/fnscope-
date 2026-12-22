# Critic 3 - Wave 7 runtime UX, streaming and end-user verification

Worktree `feature-builtin-assistant-parity`, branch `feature/builtin-parity-provider-wire`.
HEAD moved during the review (`d9ba873` -> `7afea49`). The W7 range
`feature/builtin-parity-turn-state..HEAD` touches 5 files and **no UI file**:
`crates/fnscope-server/src/{assistant.rs,agent/model.rs,lib.rs}`, `docs/contract/rust-api.md`,
`scripts/check-culture.sh`. Read-only: no source edit, no commit.

Evidence: `fnscope.db` session `as_000000000000000018f3353c5d9fd3240000` (scope `s2`, 286 durable
events, 23 steps, 55 ActionProposed / 55 Observation, sealed `final`, 23 thoughts median
19,109 ms, tasks 3/3) and `/home/spanexx/parity-logs/server-4310-run.log` (7 lines, 399 B).
Method: file review; SQLite dump of the events; esbuild-bundled `agentEvents.ts`, `scopes.ts`,
`liveStatus.ts` run over the real list and over synthetic cases with node; log inspection.

## P0

None.

## P1

### P1-1 Stop frees the composer before the turn stops, and W7 widened the worst case
- `cancelActiveTurn` aborts the fetch, posts cancel and calls `setBusy(false)` synchronously
  (`ui/src/assistant/AssistantProvider.tsx:600-619`, `:618`); composer and HUD spinner follow
  `busy`, so a second turn can start while the first still runs.
- The server cancel is cooperative: before each step
  (`crates/fnscope-agent/src/controller/mod.rs:186`) and between tool calls (`:354`), never
  inside the model call. W7 removed the 120 s global timeout and set a 300 s per-read timeout
  (`crates/fnscope-server/src/assistant.rs:1317-1319`), so a silent stream can delay a stop by
  up to 5 minutes per read, plus empty-reply retries.
- A built-in approval wait still ignores cancel for up to 600 s: `ServerPermission::ask` blocks
  on `recv_timeout` (`crates/fnscope-server/src/agent/permission.rs:13,238-254`; gate call
  `crates/fnscope-agent/src/tool.rs:576`). `wait_until` does poll the token
  (`permission.rs:43-75`) but only the server-side engines use it - the previous critic's
  finding holds for the built-in loop only.
- Rehydration retries 12 x 150 ms and then installs still-streaming turns
  (`AssistantProvider.tsx:548-570`), leaving a working row with no Stop button.
- W7 changed none of these files or behaviours.

## P2

### P2-1 One-spinner invariant is per group, not per scope (unchanged)
- `scopeEventSteps` settles within one event list (`ui/src/assistant/agentEvents.ts:423-441`),
  but the panel renders `scopeGroups` (`ui/src/assistant/AssistantPanel.tsx:803,835`) and each
  group runs the reducer separately (`agentEvents.ts:463-497`).
- Probe: `[ThoughtStarted, InterimMessage, ActionProposed, ActionStarted]` gives working per
  group `[1,1]` (two spinners) while the whole-list reducer gives 1. Not triggered by hotel-6:
  all 286 prefixes stay at max 1 working row, always the newest, and 16 groups never exceed 1
  working row in total.

### P2-2 Sealed scope and approval disagree (unchanged)
- `executionScopeEventMeta` computes `pendingApproval` before the sealed branch
  (`ui/src/assistant/scopes.ts:128-134`): a sealed scope with an unanswered ask renders
  `needs-approval` / footer "Scope open · Waiting for approval" under a lock icon
  (`scopes.ts:46-51`; `AssistantPanel.tsx:838-844,1360-1370`).
- Probe: drawer `sealed/needs-approval`, HUD `complete/Done`, `pendingPermissions` still 1, so
  the strip at `AssistantPanel.tsx:265-280,2065-2125` keeps Allow/Always/Reject for a dead call
  (`pendingPermissions` ignores sealing, `agentEvents.ts:563-587`).

### P2-3 A normal Stop reads as Issues / Needs attention (unchanged)
- `cancelled` counts as stuck (`ui/src/assistant/scopes.ts:120-124`; `liveStatus.ts:121-129`).
- Probe: sealed turn, reason `cancelled` -> drawer phase `issues`, HUD `Needs attention`.

### P2-4 Reload/export parity losses (unchanged, no regression)
- Hydration keeps seq/status/content, model/usage/durationMs, replyTo, actions and events, but
  loses context badge, mentions, viewport, live `ThoughtDelta` fragments, interrupted-turn
  actions and `busy` (`ui/src/assistant/session.ts:163-208`; deltas are live-only,
  `crates/fnscope-server/src/agent/run/sink.rs:28-34`).
- Export drops model/usage/durationMs (`ui/src/assistant/exportSession.ts:287-306` vs
  `session.ts:191-195`) and the viewport flag. W7 touches no UI file, so nothing regressed.

### P2-5 HUD completion hold is invisible for projected events (unchanged)
- `sealedAt` parses `ScopeSealed.createdAt` (`liveStatus.ts:60-67,146`), which is empty for
  historical projections (`crates/fnscope-server/src/agent/store.rs:160-166`).
- Probe: sealed projected list -> `sealedAt=null`, `liveStatusVisible=false`; persisted hotel-6
  events do carry timestamps and hold correctly.

### P2-6 HUD can attach to an older turn (unchanged)
- `deriveLiveStatus` skips the newest assistant turn when it has no events
  (`liveStatus.ts:75-83`). Probe with a newer empty streaming turn: HUD picks `turnId=6`
  (newest is 7).

### P2-7 Sealed incomplete tasks read as Done in the HUD (unchanged)
- HUD says `Done · 1/2 tasks` / badge `Done 1/2` for a sealed scope with open tasks
  (`liveStatus.ts:121-129`) while the drawer marks the list "incomplete" in warning colour
  (`AssistantPanel.tsx:853-866`). Probe confirmed.

### P2-8 W7 stream log cannot be verified from the retained log
- The retained log has **0** `assistant stream:` lines for 23 model calls (all missing), no
  duplicates and no fallback lines; it only shows the startup lines and one `[rescan]` line.
- Cause: the per-stream `eprintln!` (`crates/fnscope-server/src/assistant.rs:2023-2040`) landed
  in `7afea49` (2026-12-22 07:13 +0100), after the hotel-6 run (2026-12-21 07:47-07:55 UTC).
  The W7 report's "provider retries / stream fallbacks 0 / 0 observed" is therefore not backed
  by the retained artifact; a re-run on `7afea49` with the log kept is needed.
- Log accuracy nits in the new line: it prints before the non-stream JSON body is parsed, so a
  gateway that ignored `stream` logs `unknown/0/0` (`assistant.rs:2041-2048`); and the fallback
  guard counts `on_delta` invocations (`:1582-1594`), which increment even for empty content
  fragments (`:1980-1984`), so an empty delta can disable the non-streaming fallback.

## Verified correct
- Probe 1 on hotel-6: all 286 prefixes -> at most 1 working row, always the newest; sealed list
  -> 0 working, 0 approval; group split -> max 1 working across groups. No leak in this run.
- Final reply UX: the scope computes `sealed/complete` ("Task complete"), tasks 3/3, and the
  single failed row (duplicate-call guard on `workspace.searchFunctions`, seq 235) was recovered
  by three later successful calls of the same tool, so `hasUnresolvedFailures=false`. The premise
  of "7 ActionFailed rows" is not in the durable evidence (0 ActionFailed events); a mid-run
  drawer can transiently show Issues because the phase is prefix-sensitive, but the final state
  is honest.
- The previous critic's P1-2 (interrupted archived turn spins forever) is fixed by W6:
  probe -> drawer `sealed/complete`, HUD `Done`.
