# Defect report - running subagents cannot be opened or watched in fnscope

Date: 2026-12-22
Reporter: orchestrator (live UI observation)
Branch / tree: `feature/builtin-parity-provider-wire` @ `a9c211d`
Related docs: `.reports/builtin-assistant-parity/wave7-provider-wire.md`, `docs/drift.md`

## Reproduction

1. Fresh fnscope project `/tmp/builtin-parity/subagent-view-1` on port 4311,
   built-in runtime, `subq-savant-1.4-free` thinking `max`.
2. In the Assistant drawer, a hospitality prompt was sent with the instruction to
   delegate the whole build to a `build` subagent.
3. Parent scope `s2` emitted `ActionProposed` for the `task` tool
   (`Task · Build hotel application`) and showed `WORKING`.
4. The built-in controller opened child scope `s2.1` (`parent_scope_id = s2`,
   title `Build hotel application`) and persisted its events.

Live evidence (session `as_000000000000000018f3828208a998fa0000`):
`agent_scopes` contained `s2` (open) and `s2.1` (open, parent `s2`); `s2.1` already
had 46 `agent_events` rows while the parent row was still running. In the UI the
parent showed only the spinning `Task · Build hotel application` row; there was no
button, link, tab or session pane for `s2.1`. The child work was not openable while
it ran.

## Observed vs expected

Expected (OpenCode parity): while a child subagent is running, its parent `Task`
row is clickable (or otherwise exposes the child) and opens the child's own live
session view - its thoughts, tool calls and observations - with a way back to the
parent. A completed child remains inspectable after the parent finishes.

Observed in fnscope:
- During the run, the `Task` row is a passive status row (spinner + description).
  It cannot be clicked to view the subagent; no child events are shown.
- The only child rendering is a collapsed `<details>` block that can appear *after*
  the parent Observation is persisted, and it shows a flat list of one-line steps,
  not the child's own session/thread with live thoughts.
- Child events are arriving on the same SSE connection (`scopeId: "s2.1"`), but the
  drawer ignores them for display.

## Root causes (code inspection)

1. **Child id is unknown to the UI while it runs.** The child scope id is carried
   only by the parent `Observation` event payload `childScopeId`
   (`crates/fnscope-agent/src/controller/mod.rs:546`), which is emitted after
   `TaskTool::execute` returns (`crates/fnscope-agent/src/delegation.rs:97-160`).
   `TaskTool` blocks the parent turn for the whole child run
   (`crates/fnscope-server/src/agent/run/child.rs:46-88`), so during the child run
   there is no parent event containing `childScopeId`.
2. **`fetchChildScopes` only discovers children from persisted parent metadata.**
   `ui/src/assistant/AssistantProvider.tsx:120-146` scans events for
   `payload.childScopeId` and fetches those scope event lists. Before the parent
   Observation lands, no id is present, so no child is fetched. The periodic busy
   refresh (`AssistantProvider.tsx:770-779` -> `refreshKnownScopes` ->
   `refreshScopeEvents`, lines 448-473) only reloads known primary scopes and their
   already-known children.
3. **Live child SSE frames are stored but never rendered.**
   `AssistantProvider.tsx:665-767` receives every session scope's events, including
   child `s2.1` frames (`crates/fnscope-server/src/lib.rs:4172-4217` filters by
   session only). `onEvent` stores them in `liveEvents.current` under `s2.1` but
   `setTurns` ignores any `scopeId` not matching `/^s\d+$/`
   (`AssistantProvider.tsx:730-756`). `Turns` only carry `childScopes`, and those
   are only filled from persisted event payloads, never from these live frames.
4. **The one child UI is passive and hidden.** `AssistantPanel.tsx:1130-1145`
   renders a child only when `step.childScopeId` and
   `turn.childScopes?.[step.childScopeId]` both exist, inside a collapsed
   `<details>` (summary `Execute · s2.1`) as a list of `scopeEventSteps` labels.
   There is no clickable opener on the running `ActionProposed` row, no child
   session header/back control, no live thought stream, and no per-child route or
   drawer view.
5. **No child watcher alongside the parent.** The busy interval refreshes primary
   turn scopes only; child scopes are never independently polled while running, so
   even if the id were guessed/known the live view would not update without
   parent-side data.

## Proposed surgical change

Scope: `ui/src/assistant/` only where possible; no contract-breaking API change,
keep the built-in `task` tool protocol unchanged.

1. **Discover active children deterministically or from server metadata.**
   - Minimal client-only option: for each parent scope `s<N>`, count `task`
     `ActionProposed` events (or use the `task` tool call order) and derive child
     candidates `s<N>.<k>`; fetch them via the existing scope-events route even
     before the parent Observation arrives. Prefer combining this with existing
     `payload.childScopeId` ids and deduping.
   - Cleaner option if desired: expose child scope ids/statuses from the store
     (`agent_scopes.parent_scope_id`) through an additive route or include them in
     scope load; the key requirement is that the UI knows `s2.1` while it is open.
2. **Keep child event lists live.** Whenever child events arrive over SSE
   (`scopeId` matching a child), merge them into the parent's `childScopes` state
   (using `mergeEventLists` so transient `seq: 0` thought deltas stay ordered), and
   include known child ids in the busy refresh/poll. A running child should show
   working thoughts/tools without waiting for the parent Observation.
3. **Make the running `Task` row openable.** The `task` `ActionProposed` row gets a
   clear button/link (`Open subagent` / the row itself), enabled as soon as the
   child id is known or can be derived, with visible running state. Clicking opens
   the child in its own view (panel overlay/drawer inside the assistant or an
   expanded inline session) showing the child's scope steps with the existing
   thought/tool/observation renderer, header (`Build hotel application · s2.1`),
   status, and a Back/close control returning to the parent thread.
4. **Preserve completed child inspection.** After completion, keep the same opener
   on the `Task` row (and keep the child view accessible); do not regress the
   existing nested summary.
5. **Tests and build.** Add UI unit tests in `ui/scripts/test-lib.mjs` for:
   child id derivation/discovery from an in-flight `task` call, live child event
   merging, and rendering/mapping of the child view; keep `npm run check` and
   `npm test` green. Rebuild `ui/dist` and verify in the browser while a child is
   running (click the task row, see child thoughts/tools updating live, return to
   parent, reload after completion). Session `as_000000000000000018f3828208a998fa0000`
   and `/home/spanexx/parity-logs/server-4311-subagent.log` are available as
   reproduction evidence; the server on port 4311 is still running and must be
   stopped/cleaned by the orchestrator after verification.

## Constraints

- Keep `mcp` saved default, no contract/schema-breaking changes, no evidence archive
  overwrites.
- Child scopes remain `s<parent>.<k>` with `parent_scope_id`; do not add a second
  agent runtime or fake messages. The child's event stream is the same
  `agent_events` shape already consumed by `scopeEventSteps`.
- UI assets are rebuilt by the orchestrator (`bash ui/build.sh`); worker edits
  source/tests and reports files and tests.
