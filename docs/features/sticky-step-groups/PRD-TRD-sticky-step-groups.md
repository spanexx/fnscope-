# PRD-TRD - sticky step groups with tool/action summaries

Status: Implemented

## Group summaries

`ui/src/assistant/groupSummary.ts` exports `GroupSummaryPart` and
`summarizeGroup(steps)`:
- counts unique edited/wrote files, shell commands/failures, code runs
  (`tool` = `code.run`/`code_run` or `Code run` label), searches, reads, other
  tool calls, and thoughts;
- info-only rows (step limit, retry, answered question, compaction, stop) do
  not inflate counts;
- header text joins parts in order: `Edited …`, `Wrote …`, `Ran N command(s)`,
  `Ran N code run(s)`, searches, `Read …`, `Used N tool(s)`, `N failed`;
- falls back to `N thought(s)` for thought-only groups or `N action(s)` for
  unknown action rows; never `N steps`.

`AssistantStream.tsx` renders the summary parts with error tone preserved and
makes the group header sticky (`sticky top-0 z-10 bg-panel/95 backdrop-blur-sm`)
inside the assistant scroll container.

## Tests

`ui/scripts/test-lib.mjs` covers existing shell/search/file summary copy, new
code-run/tool/thought summaries, and sticky header source markup.
