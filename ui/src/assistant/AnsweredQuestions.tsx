import React, { useEffect, useState } from 'react';
import { Check, X } from 'lucide-react';
import type { ScopeDescriptor } from '../api';
import {
  ANSWERED_QUESTIONS_EVENT,
  answeredQuestionAnswerText,
  answeredQuestionEntries,
  type AnsweredQuestionEntry,
} from './answeredQuestionHistory';
import {
  fetchOrchestratorQuestions,
  type OrchestratorQuestion,
} from './orchestratorApi';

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
      {entries.map((entry) => {
        const answered = entry.status === 'answered';
        return (
          <div
            key={entry.id}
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
                    <span className="shrink-0 font-mono text-[10px] text-faint">
                      {item.header}
                    </span>
                  ) : null}
                  <span className="min-w-0 break-words text-muted">
                    {answeredQuestionAnswerText(item.answers)}
                  </span>
                </div>
              ))}
            </div>
          </div>
        );
      })}
    </section>
  );
}

/**
 * Durable answered-question history for the thread. Polls the same questions
 * route as the dock and refreshes immediately when the dock settles.
 */
export default function AnsweredQuestions({ scope }: { scope: ScopeDescriptor | null }) {
  const [rows, setRows] = useState<OrchestratorQuestion[]>([]);
  const scopeId = scope?.id ?? '';
  const compatibility = scope?.compatibility === true;

  useEffect(() => {
    setRows([]);
    if (!scope || compatibility) return undefined;
    const controller = new AbortController();
    const load = () => {
      fetchOrchestratorQuestions(scope, controller.signal)
        .then((next) => {
          if (!controller.signal.aborted) setRows(next);
        })
        .catch(() => {
          // Older servers lack the route; the history simply stays hidden.
        });
    };
    load();
    const timer = window.setInterval(load, 4000);
    window.addEventListener(ANSWERED_QUESTIONS_EVENT, load);
    return () => {
      controller.abort();
      window.clearInterval(timer);
      window.removeEventListener(ANSWERED_QUESTIONS_EVENT, load);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scopeId, compatibility]);

  const entries = answeredQuestionEntries(rows);
  return <AnsweredQuestionList entries={entries} />;
}
