# IMPL - sticky step groups with tool/action summaries

Status: Implemented

## Files

- `ui/src/assistant/groupSummary.ts`: extracted pure summary (thoughts, code
  runs, tools, files, commands, failures).
- `ui/src/assistant/streamFormat.ts`: removed old `summarizeGroup` block and
  tightened debt ceiling in `scripts/modularity-debt.txt` (791 -> 734).
- `ui/src/assistant/AssistantStream.tsx`: imports `summarizeGroup` from
  `groupSummary`, sticky group header class.
- `ui/scripts/test-lib.mjs`: updated/added summary assertions + sticky check.
- `ui/dist/*`: rebuilt bundle.
- `docs/features/sticky-step-groups/*`: this pack.
