# Active subagents rail (black-box module)

The wide/detached assistant side rail shows a compact, read-only **Active subagents** card
while subagent sessions exist for the current project scope. This is a small visibility list,
not the future orchestrator dashboard.

## Module contract

- `ui/src/assistant/subagentRail.ts` — pure, DOM-free projection facade.
  - Inputs: `sessions` (`sessionKind`, `status`, `label`, `eventScopeId`, `updatedAt`,
    compatible with `AgentSessionView`) and `turns` (`turn.childScopes` plus `Observation`
    events carrying `payload.childScopeId`).
  - `activeSubagentRows(sessions, turns)` returns only `sessionKind === 'subagent'` rows whose
    status is active (`running`, `queued`, `working`, `active`, `pending`), each with
    `id`, `name` (session label or id), normalized `status`, `scopeId` (`eventScopeId`),
    `detail` (latest child-scope activity summary when available) and `updatedAt`.
  - Sort order: running/working first, then queued/pending, then `updatedAt` descending,
    then name and id for deterministic ties.
  - `subagentRailSummary(sessions, turns, maxRows = SUBAGENT_RAIL_MAX_ROWS)` bounds the
    projection to `SUBAGENT_RAIL_MAX_ROWS` (8) active rows and reports `activeCount`,
    `hiddenCount`, `totalCount`, `inactiveCount`, `hasSubagents`, `maxHeightPx`
    (`SUBAGENT_RAIL_MAX_HEIGHT_PX` = 184) and `maxRows`.
- `ui/src/assistant/ActiveSubagents.tsx` — presentational body only. It renders the projected
  rows (status dot, name, compact `status · scope · detail` line), an overflow line when
  rows are capped, and a compact `No active subagents.` state for dormant subagents.
- `ui/src/assistant/AssistantSideRail.tsx` — owns data acquisition and section chrome:
  polls `fetchAgentSessions` while the rail is mounted, feeds `useAssistant().turns` into
  `subagentRailSummary`, hides the section when no subagent session exists, and wraps
  `ActiveSubagents` in the existing bounded `RailScroll`.

## Boundary and visual rules

- Section shell matches the other rail cards: `flex max-h-[184px] min-h-0 shrink-0
  flex-col rounded-xl border border-line bg-panel/70 p-3`.
- Row count is capped in the pure projection and height is capped by `max-h-[184px]` plus
  `RailScroll`, so the section never grows unbounded inside the rail.
- Suspended, idle, failed, cancelled and completed subagents are excluded from the active
  list; they still count toward `totalCount`/`inactiveCount` so the section can disappear
  when no subagents exist and show the empty state when only dormant ones remain.
- No click handlers or fake controls: the card is read-only.

## Non-goals

- No orchestrator dashboard, spawning, steering, closing, navigation into a subagent
  session, or message inspection. Those belong to the future orchestrator dashboard.
- No new backend route or Rust changes; the module consumes the existing session list and
  turn child-scope projections.
- No redesign of the rail's existing Tasks, Watchers or Blueprint State cards.
