# Assistant polish — PRD-TRD

Status: Verified
Slug: assistant-polish
Date: 2026-12-31

## Scope

Four UI-only polish changes to the assistant surface, with no Rust or shared drift/ledger edits:

1. **Collapsed Code Mode run cards** — `ui/src/assistant/CodeRunCard.tsx`.
2. **Quiet answered-question history** — new pure `ui/src/assistant/answeredQuestionHistory.ts` and
   `ui/src/assistant/AnsweredQuestions.tsx`, refreshed from `QuestionDock.tsx` settle and
   rendered in the `AssistantPanel.tsx` thread.
3. **Compaction visual verification** — keep `CompactionDivider.tsx` as-is; prove it is wired
   into the timeline and tested.
4. **Active subagents rail card** — new pure `ui/src/assistant/subagentRail.ts` and
   presentational `ui/src/assistant/ActiveSubagents.tsx`, mounted in
   `ui/src/assistant/AssistantSideRail.tsx`.

## Requirements

### R1 Code run default collapsed

- The outer `<details>` in `CodeRunCard` has no `open` attribute (`data-code-run-details`).
- The summary remains always visible and rotates its chevron on open (`group-open:rotate-90`).
- The summary shows call count + elapsed time on success and the error message with `text-err`
  styling on failure; the script, calls, result, logs and raw JSON remain inside the collapsed body.

### R2 Answered-question timeline output

- Pure projection `answeredQuestionEntries(rows)` filters out `status === 'pending'`, drops
  malformed rows, keeps `answered` and `rejected`, maps each question prompt to its header/short
  label and recorded answer strings, and exposes `outcome` (`Answered` / `Dismissed`).
- `AnsweredQuestions` polls `fetchOrchestratorQuestions` (same durable route as the dock) on
  mount and every 4s, and refreshes immediately on the `fnscope:questions-updated` window event.
- `PendingQuestionsPanel.settle` dispatches that event after an answer or dismiss succeeds.
- `AnsweredQuestionList` renders muted, non-error rows (`data-answered-questions`,
  `data-answered-question`, `data-question-status`) with a small check icon for answered and a
  muted X for dismissed, the status + short label, and every answer/free-text value.
- Rendered inside the scrollable thread after turns in `AssistantPanel.tsx`; history survives
  reload and works for multiple questions/tabs because it follows the durable rows.

### R3 Compaction visual

- No design changes. Confirm `agentEvents.ts` parses `CompactionQueued/Started/Completed/Failed`
  into steps with `compaction`, `AssistantStream.tsx` `StepRow` renders `<CompactionDivider>`,
  pending `/compact` renders the queued divider in `PendingQueue.tsx`, and render tests cover
  queued, started, completed collapsed/expanded and failed states.

### R4 Active subagents rail

- Pure facade `subagentRail.ts`:
  - `SUBAGENT_RAIL_MAX_HEIGHT_PX = 184`, `SUBAGENT_RAIL_MAX_ROWS = 8`.
  - `activeSubagentRows(sessions, turns)`: filter `sessionKind === 'subagent'` and active status
    (`running`, `queued`, `working`, `active`, `pending`); attach latest child-scope activity from
    `turn.childScopes[session.eventScopeId]` or `Observation.payload.childScopeId`; sort running
    before queued, then `updatedAt` descending, then name/id.
  - `subagentRailSummary(sessions, turns, maxRows)`: return `visible` (bounded), `activeCount`,
    `hiddenCount`, `totalCount`, `inactiveCount`, `hasSubagents`, `maxHeightPx`, `maxRows`.
- `AssistantSideRail.tsx` polls `fetchAgentSessions` every 2s while mounted (also refresh on
  `fnscope:watcher-run`), computes the summary from sessions + `useAssistant().turns`, and renders
  the section only when `hasSubagents` is true.
- Section shell uses `data-rail-subagents`, `flex max-h-[184px] min-h-0 shrink-0 flex-col
  rounded-xl border border-line bg-panel/70 p-3`, the existing `RailScroll` bounded scroller, a
  `Users` icon, header count, and `ActiveSubagents` body. No buttons or navigation.
- `ActiveSubagents.tsx` renders rows with status dot (`animate-pulse` for running), truncated name,
  and `status · scopeId · detail` line; shows compact `No active subagents.` for dormant-only
  scopes and `+N more active` when capped.

## TRD / file map

| File | Responsibility |
| --- | --- |
| `ui/src/assistant/CodeRunCard.tsx` | collapse-by-default details + `data-code-run-details` |
| `ui/src/assistant/answeredQuestionHistory.ts` | pure answered/rejected projection + answer formatting + event name |
| `ui/src/assistant/AnsweredQuestions.tsx` | polling wrapper + pure presentational `AnsweredQuestionList` |
| `ui/src/assistant/QuestionDock.tsx` | dispatch `fnscope:questions-updated` after settle |
| `ui/src/assistant/OrchestratorCards.tsx` | re-export `AnsweredQuestions` |
| `ui/src/assistant/AssistantPanel.tsx` | one-line `<AnsweredQuestions scope={scope} />` in thread (line count kept at 1754) |
| `ui/src/assistant/subagentRail.ts` | pure subagent rail projection facade + bounds constants |
| `ui/src/assistant/ActiveSubagents.tsx` | read-only rail list body |
| `ui/src/assistant/AssistantSideRail.tsx` | session polling + bounded section shell with `RailScroll` |
| `docs/concepts/assistant-sidebar-subagents.md` | black-box module contract, boundary and non-goals |
| `ui/scripts/test-lib.mjs` | projection, rendering and wiring tests |

## Non-goals / constraints

- No Rust, `docs/drift.md` or `.reports/` edits.
- No orchestrator dashboard, subagent controls, or new backend routes.
- No changes to existing rail cards or compaction visuals.
- All new files stay under the 450-line hard cap; ceiling files stay at their manifest line counts.
