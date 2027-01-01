# PRD-TRD - anchor answered questions in their asking turn

Status: Implemented

## Behavior

- `POST .../questions/{id}/answer` and `/reject` append a durable
  `QuestionAnswered` event to the event scope bound to `question.turn_id`
  (payload: `questionId`, `turnId`, `status` = `answered|rejected`, `questions`,
  `answers`) and broadcast it on the live stream. If the turn has no bound
  scope, no event is emitted (route still succeeds).
- `answeredQuestionEntryFromEvent` parses the event payload into the existing
  `AnsweredQuestionEntry` shape; malformed/empty payloads return null.
- `agentEvents.ts` maps `QuestionAnswered` to one `info` timeline step carrying
  `answeredQuestion`.
- `AssistantStream.tsx` renders that step with `AnsweredQuestionRow` (muted
  check/cross + `Answered`/`Dismissed` + label + answers).
- `AssistantPanel.tsx` no longer renders the bottom-pinned global
  `AnsweredQuestions` block; `QuestionDock` no longer dispatches the obsolete
  refetch event.
