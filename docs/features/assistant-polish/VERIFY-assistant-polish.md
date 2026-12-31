# Assistant polish — VERIFY

Status: Verified
Slug: assistant-polish
Date: 2026-12-31

## Commands and real output

- `npm --prefix ui test` → `# tests 292`, `# pass 292`, `# fail 0`, `# duration_ms 21841`.
  New/updated coverage:
  - `code.run keeps the script input, nested calls and result visible` (updated: no default-open
    details) and `code run cards stay collapsed by default and keep summary and failures visible`
    (server-render asserts no `open` attr on success/failure, summary + `text-err` visible).
  - `answered questions project into a quiet transcript history and refresh after settle` (pure
    projection, answered/rejected/free-text rendering, muted non-error classes, settle event and
    `AssistantPanel` mount wiring).
  - `subagent rail projection keeps only active rows, sorts and bounds them` (active filtering,
    status/updated ordering, child-scope/observation detail, cap 8 / height 184, empty and
    overflow rendering, rail section wiring and docs).
  - `compaction events parse defensively and map onto timeline steps`,
    `compaction divider renders queued, running, collapsed/expanded summary and failed states`
    (already present; extended with `StepRow` `step.compaction` wiring assertion) and
    `compaction divider is reachable from the timeline stream and renders collapsed` (renders
    `AssistantScopeStream` with a `CompactionCompleted` event and asserts the collapsed divider).
- `bash ui/build.sh` → `dist/index.html 1283`, `dist/theme.js 516`, `dist/app.js 2737821`,
  `dist/app.css 98019` (2,837,639 total); build exited 0.
- `npm --prefix ui run check` → `UI_CHECK_OK (357 source files)`.
- `bash scripts/check-modularity.sh` → `MODULARITY_OK: scanned 893 files, 58 debt entries (hard cap 450 lines)`
  (`AssistantPanel.tsx` kept at 1754, `AssistantStream.tsx` kept at 1068, no manifest change).
- `bash scripts/check-culture.sh` → `CULTURE_OK` (including `DECISION_RECORD` for
  `docs/features/assistant-polish/GRILL-assistant-polish.txt` and `DOC_HEADING` for
  `docs/concepts/assistant-sidebar-subagents.md`).

## Compaction visual answer

Already implemented before this pack; no redesign was made. `CompactionDivider.tsx` renders
queued, started, failed and collapsed/expanded completed states; `agentEvents.ts` maps
`CompactionQueued/Started/Completed/Failed` events to steps with `compaction`;
`AssistantStream.tsx` `StepRow` renders it in the timeline; `PendingQueue.tsx` renders the
queued divider for `/compact`. Reachability is proven by the rendering tests listed above.

## Notes

- No Rust crates, `docs/drift.md` or `.reports/` files were edited.
- `ui/node_modules` was temporarily symlinked from the main tree for the UI checks and removed
  before commit.
