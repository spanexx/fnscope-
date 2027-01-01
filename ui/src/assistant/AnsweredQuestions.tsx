import React from 'react';
import { Check, X } from 'lucide-react';
import {
  answeredQuestionAnswerText,
  type AnsweredQuestionEntry,
} from './answeredQuestionHistory';

/** Muted, compact, non-error body used by both timeline rows and previews. */
function AnsweredQuestionBody({ entry }: { entry: AnsweredQuestionEntry }) {
  const answered = entry.status === 'answered';
  return (
    <div
      data-answered-question={entry.id}
      data-question-status={entry.status}
      className="flex min-w-0 items-start gap-1.5 text-[11.5px] leading-4"
    >
      {answered ? (
        <Check className="mt-0.5 h-3 w-3 shrink-0 text-ok/80" aria-hidden="true" />
      ) : (
        <X className="mt-0.5 h-3 w-3 shrink-0 text-faint" aria-hidden="true" />
      )}
      <div className="min-w-0 flex-1">
        <div className="flex min-w-0 flex-wrap items-baseline gap-1">
          <span className="font-medium text-muted">{entry.outcome}</span>
          <span className="text-faint" aria-hidden="true">{'\u00b7'}</span>
          <span className="min-w-0 break-words text-muted/90">{entry.label}</span>
        </div>
        {entry.items.map((item, index) => (
          <div
            key={`${entry.id}-${index}`}
            data-answered-item={index}
            className="mt-0.5 flex min-w-0 flex-wrap items-baseline gap-1 pl-0.5"
          >
            {entry.items.length > 1 ? (
              <span className="shrink-0 font-mono text-[10px] text-faint">{item.header}</span>
            ) : null}
            <span className="min-w-0 break-words text-muted">
              {answeredQuestionAnswerText(item.answers)}
            </span>
          </div>
        ))}
      </div>
    </div>
  );
}

/** Pure presentational list: muted, compact, non-error timeline output. */
export function AnsweredQuestionList({
  entries,
}: {
  entries: readonly AnsweredQuestionEntry[];
}) {
  if (!entries.length) return null;
  return (
    <section
      data-answered-questions
      aria-label="Answered questions"
      className="min-w-0 space-y-1 px-1 py-0.5"
    >
      {entries.map((entry) => (
        <AnsweredQuestionBody key={entry.id} entry={entry} />
      ))}
    </section>
  );
}

/** Timeline row anchored beside the question.ask step that produced it. */
export function AnsweredQuestionRow({ entry }: { entry: AnsweredQuestionEntry }) {
  return (
    <li
      data-agent-event="QuestionAnswered"
      data-answered-question-row={entry.id}
      className="my-1 min-w-0 px-1 py-0.5"
    >
      <AnsweredQuestionBody entry={entry} />
    </li>
  );
}
