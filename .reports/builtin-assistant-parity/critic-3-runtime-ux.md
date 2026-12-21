# Critic 3 - Runtime UX, streaming and end-user verification

Worktree `feature-builtin-assistant-parity`; actual HEAD `e3ed637` (W4) on
`feature/builtin-parity-permission-hardening` with uncommitted W5 permission edits, not the
provider-retry stack top named in the brief. Read-only: no source edit, no commit.

Method: file review of the assistant UI and the server turn path; `npm --prefix ui test`
(190/190 pass); scratch reducer probe `/tmp/critic3-probe.mjs` (11 cases, every expectation
below reproduced); the mid-run screenshot.

## P0

None.

## P1

### P1-1 Stop returns the composer to idle before the turn is stopped
- The Stop button only exists while `busy` (`ui/src/assistant/AssistantComposer.tsx:657-666`).
- `cancelActiveTurn` aborts the fetch, posts the cancel route and sets `busy` false at once
  (`ui/src/assistant/AssistantProvider.tsx:600-619`).
- Server cancel is cooperative: checked once per model step
  (`crates/fnscope-agent/src/controller/mod.rs:186`) and between tool calls (`:354`). The
  in-flight model call is not abortable (the model trait has no cancel token), and W4 provider
  retries can extend it by seconds. A pending permission wait ignores the token for up to
  600 s (`crates/fnscope-server/src/agent/permission.rs:13,232-248`).
- Rehydration waits only 12 x 150 ms and then installs still-streaming turns
  (`AssistantProvider.tsx:548-579`), so the scope footer keeps its spinner
  (`ui/src/assistant/AssistantPanel.tsx:838-844`) and the newest row stays `working`
  (`:982-983`, `:1025-1026`) with no Stop button left.
- `busy` false also re-enables the composer (`AssistantProvider.tsx:1343`), so a second turn can
  start while the first still runs (the runs registry allows concurrent scope ids,
  `crates/fnscope-server/src/agent/runs.rs:36-51`).

### P1-2 An interrupted archived turn spins forever
- `deriveLiveStatus` and `executionScopeEventMeta` only look for `ScopeSealed` in events
  (`ui/src/assistant/liveStatus.ts:88`, `ui/src/assistant/scopes.ts:104`); `turn.status` is
  ignored.
- Hydration restores `status: interrupted` (`ui/src/assistant/session.ts:185-190`) and startup
  marks dangling streaming messages interrupted
  (`crates/fnscope-store/src/lib.rs:3277-3284`).
- Probe: an interrupted turn ending in `ThoughtStarted`/`ActionStarted` yields drawer
  `open/working` and HUD `working/Working` at `now=1e12`. A crash or killed process leaves a
  permanent spinner and "Working" badge after reload.

## P2

### P2-1 The one-spinner invariant is per group, not per scope
`scopeEventSteps` settles within one call (`ui/src/assistant/agentEvents.ts:423-433`), but the
panel renders `scopeGroups` (`AssistantPanel.tsx:803,835`) and `scopeGroups` calls
`scopeEventSteps` per buffer split at `InterimMessage` (`agentEvents.ts:463-497`). Probe:
`ThoughtStarted` without completion + `InterimMessage` + tool events gives
`workingPerGroup=1,1` (two spinners); the whole-list reducer is clean (`working=1`). Reachability
is low with built-in ordering (completion precedes interim,
`controller/mod.rs:308-321`), but it contradicts the Wave-2 guarantee for a missing frame.

### P2-2 HUD can attach to an old turn
`deriveLiveStatus` skips the newest assistant turn when it has no events
(`ui/src/assistant/liveStatus.ts:76-83`), so it can return an older unsealed turn; probe shows it
stays visible forever. The round-button spinner is `busy`-driven
(`ui/src/assistant/LiveOperatorHud.tsx:623-627`) while the ticker is event-driven, so they
disagree after Stop or reload.

### P2-3 Sealed scope and approval disagree
- `executionScopeEventMeta` reports `needs-approval` from raw events even when sealed
  (`ui/src/assistant/scopes.ts:117-123`); the footer then reads "Scope open · Waiting for
  approval" under a lock icon (`scopes.ts:46-51,135`; `AssistantPanel.tsx:838-844,1360-1370`).
- `deriveLiveStatus` says Done because the seal mapping erased the approval row
  (`liveStatus.ts:121-129`; `agentEvents.ts:435-441`). Probe:
  `HUD=complete/Done drawer=needs-approval`.
- `pendingPermissions` ignores sealing (`agentEvents.ts:563-587`), so the bottom strip
  (`AssistantPanel.tsx:265-280,2065-2125`) keeps actionable Allow/Always/Reject buttons for a
  dead call. The reply route answers 404 (`crates/fnscope-server/src/lib.rs:4817-4824`) and the
  rejected promise is unhandled (`AssistantProvider.tsx:1613-1624`; `AssistantPanel.tsx:2102`).
- A normal Stop also reads as Issues/Needs attention because `cancelled` counts as stuck
  (`scopes.ts:108-123`; `liveStatus.ts:121-129`).

### P2-4 Reload/export parity
- Reload keeps seq/status/content, model/usage/durationMs, replyTo, actions (complete or
  awaiting_confirmation only), durable events and child scopes
  (`ui/src/assistant/session.ts:163-208`; `AssistantProvider.tsx:159-198`).
- Reload loses the context-summary badge, mention chips, viewport flag, live `ThoughtDelta`
  fragments, actions on interrupted turns, and the local `busy` flag.
- Export keeps refs, content/status, context/mentions/replyTo/actions, completed thinking,
  folded tool calls, persisted events minus `ThoughtDelta`, child scopes and trace
  (`ui/src/assistant/exportSession.ts:268-324`).
- Export loses turn model/usage/durationMs (`exportSession.ts:287-306` vs `session.ts:191-195`);
  probe confirms `export=lost hydration=kept`. It also loses the viewport flag, the live event
  tail (events are replaced by the persisted fetch, `AssistantPanel.tsx:653-679`) and traces
  for turns without `seq`.

### P2-5 HUD completion is invisible without timestamps
`sealedAt` is parsed from `ScopeSealed.createdAt` (`liveStatus.ts:60-67,146`); projected events
carry an empty `createdAt` (`crates/fnscope-server/src/agent/store.rs:160-166`), so
`liveStatusVisible` returns false and no completion shows (`liveStatus.ts:162-171`). Probe
confirmed.

### P2-6 Possible run-registry leak on Stop
The UI aborts the ask fetch before posting cancel (`AssistantProvider.tsx:605-609`). If axum
drops the handler future, `runs.end` (`crates/fnscope-server/src/lib.rs:3524-3526`;
`runs.rs:54-63`) never runs, leaving a dead entry; every project delete then waits the full 5 s
(`lib.rs:2194-2202`). Reasoning only, not reproduced.

### P2-7 Sealed incomplete tasks read as Done in the HUD
`liveStatus` says "Done · 3/6 tasks" with an ok badge for a sealed scope with open tasks
(`liveStatus.ts:121-129`), while the drawer marks the list "incomplete" in warning color
(`AssistantPanel.tsx:853-866`).

## Verified correct
- `scopeEventSteps`: interleaved list -> `rows=3 working=1 newest=thought-2`; sealed list ->
  zero working rows and no `callId`.
- Screenshot (`mid-run-scrolled-up.png`): the earlier Thought row is settled (check, summary,
  3s) while the newest group has exactly one active Thought row; footer
  `SCOPE OPEN · WORKING · #s2` matches.
- Task `in_progress` normalizes to `pending` on seal; the completion hold expires exactly at
  `COMPLETION_HOLD_MS` (6000 ms); `npm --prefix ui test` 190/190.
