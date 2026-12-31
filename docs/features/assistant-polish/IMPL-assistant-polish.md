# Assistant polish — IMPL

Status: Done
Slug: assistant-polish
Date: 2026-12-31

## Plan

- [x] **R1** Remove `open` from `CodeRunCard` details, add `data-code-run-details`, keep summary
  and failed styling; update existing code.run test and add server-render collapse test.
- [x] **R2** Add `answeredQuestionHistory.ts` (pure `answeredQuestionEntries`,
  `answeredQuestionAnswerText`, `ANSWERED_QUESTIONS_EVENT`), `AnsweredQuestions.tsx`
  (`AnsweredQuestionList` + polling wrapper), dispatch event from `QuestionDock.tsx`, re-export
  from `OrchestratorCards.tsx`, mount one line in `AssistantPanel.tsx` without changing its line
  count (1754).
- [x] **R3** Leave `CompactionDivider.tsx` unchanged; add stream-wiring assertion to the existing
  compaction divider test and a timeline render test for `AssistantScopeStream` with a
  `CompactionCompleted` event.
- [x] **R4** Add `subagentRail.ts` pure projection with `SUBAGENT_RAIL_MAX_HEIGHT_PX = 184` and
  `SUBAGENT_RAIL_MAX_ROWS = 8`; add `ActiveSubagents.tsx` presentational body; add session polling,
  `subagentRailSummary`, and bounded `data-rail-subagents` section to `AssistantSideRail.tsx`.
- [x] **Docs** Add `docs/concepts/assistant-sidebar-subagents.md` and this feature pack.
- [x] **Verification** Run `npm --prefix ui test`, `bash ui/build.sh`, `npm --prefix ui run check`,
  `bash scripts/check-modularity.sh`, `bash scripts/check-culture.sh`; record results in
  `VERIFY-assistant-polish.md`; commit local changes with explicit paths.

## Decisions

- Answered history follows durable question rows rather than per-turn event matching because
  `OrchestratorQuestion.turnId` is a server turn id not present on the local UI `Turn`; placing
  the compact history at the end of the transcript keeps it reload-safe for all tabs.
- The rail section shell stays in `AssistantSideRail.tsx` so it shares the exact Tasks/Watchers
  max-height and `RailScroll` conventions; logic lives in the pure facade + presentational body.
- No new `RailScroll` extraction; existing helper remains unchanged.

## Deviations

- The pure answered-question helper is named `answeredQuestionHistory.ts` instead of
  `answeredQuestions.ts` to avoid a case-only filename collision with `AnsweredQuestions.tsx`
  on the Windows/WSL case-insensitive lane. Same contract; docs and tests use the new name.
- Rust, `docs/drift.md` and `.reports/` untouched.
