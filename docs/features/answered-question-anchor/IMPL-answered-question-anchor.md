# IMPL - anchor answered questions in their asking turn

Status: Implemented

## Files

- `crates/fnscope-server/src/routes/question_routes.rs`: `publish_question_resolution`
  appends/broadcasts durable `QuestionAnswered` on answer/reject.
- `ui/src/assistant/answeredQuestionHistory.ts`: event payload parser.
- `ui/src/assistant/AnsweredQuestions.tsx`: shared muted body + timeline row.
- `ui/src/assistant/agentEvents.ts`: `QuestionAnswered` projection.
- `ui/src/assistant/AssistantStream.tsx`: route `answeredQuestion` rows.
- `ui/src/assistant/AssistantPanel.tsx`, `QuestionDock.tsx`,
  `OrchestratorCards.tsx`: remove bottom-pinned history.
- `ui/scripts/test-lib.mjs`: event parser/projection and no-bottom assertions.
- `scripts/modularity-debt.txt`: tightened ceilings for trimmed files.
- `ui/dist/*`: rebuilt bundle.
