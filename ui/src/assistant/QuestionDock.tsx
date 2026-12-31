import React, { useEffect, useMemo, useState } from 'react';
import { Check, ChevronLeft, ChevronRight, HelpCircle, Loader2, X } from 'lucide-react';
import type { ScopeDescriptor } from '../api';
import {
  answerOrchestratorQuestion,
  fetchOrchestratorQuestions,
  rejectOrchestratorQuestion,
  type OrchestratorQuestion,
} from './orchestratorApi';
import {
  answersForRequest,
  clampQuestionTab,
  pickQuestionOption,
  questionProgressLabel,
  type QuestionPrompt,
} from './questionModel';
import { ANSWERED_QUESTIONS_EVENT } from './answeredQuestionHistory';

function setAt<T>(rows: T[], index: number, value: T): T[] {
  const next = [...rows];
  while (next.length <= index) next.push(undefined as unknown as T);
  next[index] = value;
  return next;
}

/** Grouped OpenCode-style question dock rendered with fnscope's panel primitives. */
export function PendingQuestionsPanel({ scope }: { scope: ScopeDescriptor | null }) {
  const [requests, setRequests] = useState<OrchestratorQuestion[]>([]);
  const [tab, setTab] = useState(0);
  const [selected, setSelected] = useState<string[][]>([]);
  const [custom, setCustom] = useState<string[]>([]);
  const [customOn, setCustomOn] = useState<boolean[]>([]);
  const [busy, setBusy] = useState<'answer' | 'reject' | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [refreshTick, setRefreshTick] = useState(0);
  const scopeId = scope?.id ?? '';

  useEffect(() => {
    if (!scope || scope.compatibility) {
      setRequests([]);
      return undefined;
    }
    const controller = new AbortController();
    const load = () => {
      fetchOrchestratorQuestions(scope, controller.signal)
        .then((rows) => {
          if (!controller.signal.aborted) {
            setRequests(rows.filter((row) => row.status === 'pending'));
          }
        })
        .catch(() => {
          // Older servers lack the route; the dock simply stays hidden.
        });
    };
    load();
    const timer = window.setInterval(load, 4000);
    return () => {
      controller.abort();
      window.clearInterval(timer);
    };
  }, [scopeId, scope?.compatibility, refreshTick]);

  const active = useMemo(() => {
    const pending = requests.filter((row) => row.status === 'pending');
    return pending.length ? pending[pending.length - 1] : null;
  }, [requests]);
  const activeId = active?.id ?? '';
  const total = active?.questions.length ?? 0;
  const safeTab = clampQuestionTab(tab, total);
  const question: QuestionPrompt | undefined = active?.questions[safeTab];

  useEffect(() => {
    setTab(0);
    setSelected(active ? active.questions.map(() => []) : []);
    setCustom(active ? active.questions.map(() => '') : []);
    setCustomOn(active ? active.questions.map(() => false) : []);
    setError(null);
  }, [activeId]);

  if (!scope || !active || !question) return null;

  const picked = selected[safeTab] ?? [];
  const customText = custom[safeTab] ?? '';
  const customActive = customOn[safeTab] === true;
  const isLast = safeTab >= total - 1;
  const answers = answersForRequest(active.questions, selected, custom, customOn);

  const goTab = (next: number) => {
    if (busy) return;
    setTab(clampQuestionTab(next, total));
    setError(null);
  };

  const chooseOption = (label: string) => {
    if (busy) return;
    setError(null);
    setSelected((rows) =>
      setAt(rows, safeTab, pickQuestionOption(rows[safeTab] ?? [], label, question.multiple))
    );
    if (!question.multiple) setCustomOn((rows) => setAt(rows, safeTab, false));
  };

  const chooseCustom = (value: string, forceOn = false) => {
    if (busy) return;
    setError(null);
    setCustom((rows) => setAt(rows, safeTab, value));
    if (forceOn || value.trim().length > 0) {
      setCustomOn((rows) => setAt(rows, safeTab, true));
      if (!question.multiple) setSelected((rows) => setAt(rows, safeTab, []));
    }
  };

  const toggleCustom = () => {
    if (busy) return;
    setError(null);
    if (!question.multiple) {
      setCustomOn((rows) => setAt(rows, safeTab, true));
      setSelected((rows) => setAt(rows, safeTab, []));
      return;
    }
    setCustomOn((rows) => setAt(rows, safeTab, !(rows[safeTab] === true)));
  };

  const settle = async (kind: 'answer' | 'reject') => {
    if (busy) return;
    setBusy(kind);
    setError(null);
    try {
      if (kind === 'answer') {
        await answerOrchestratorQuestion(scope, active.id, answers);
      } else {
        await rejectOrchestratorQuestion(scope, active.id);
      }
      setRequests([]);
      setRefreshTick((tick) => tick + 1);
      window.dispatchEvent(new Event(ANSWERED_QUESTIONS_EVENT));
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
      setRefreshTick((tick) => tick + 1);
    } finally {
      setBusy(null);
    }
  };

  const submit = () => {
    if (!isLast) {
      goTab(safeTab + 1);
      return;
    }
    void settle('answer');
  };

  return (
    <div
      data-pending-questions
      onKeyDown={(event) => {
        if (event.key === 'Escape') {
          event.preventDefault();
          void settle('reject');
        } else if ((event.metaKey || event.ctrlKey) && event.key === 'Enter') {
          event.preventDefault();
          submit();
        }
      }}
      className="assistant-col shrink-0 border-t border-accent/25 bg-accent/[0.04] px-3 py-2"
    >
      <div data-question-card={active.id} className="space-y-2">
        <div className="flex items-center gap-1.5">
          <HelpCircle className="h-3 w-3 shrink-0 text-accent" aria-hidden="true" />
          <span
            data-question-header
            className="min-w-0 truncate text-[11px] font-semibold uppercase tracking-[0.08em] text-accent"
          >
            {question.header}
          </span>
          <span className="ml-auto flex shrink-0 items-center gap-1.5">
            {total > 1 ? (
              <span data-question-progress className="flex items-center gap-1">
                {active.questions.map((item, index) => {
                  const answered =
                    answers[index]?.some((value) => value.trim().length > 0) ?? false;
                  return (
                    <button
                      key={item.header + index}
                      type="button"
                      data-question-tab={index}
                      data-active={index === safeTab ? 'true' : 'false'}
                      data-answered={answered ? 'true' : 'false'}
                      disabled={!!busy}
                      aria-label={`Question ${index + 1}`}
                      onClick={() => goTab(index)}
                      className={`h-1.5 w-4 rounded-full transition-colors disabled:opacity-50 ${
                        index === safeTab ? 'bg-accent' : answered ? 'bg-accent/60' : 'bg-line-strong'
                      }`}
                    />
                  );
                })}
              </span>
            ) : null}
            {total > 1 ? (
              <span data-question-progress-label className="font-mono text-[10px] text-muted">
                {questionProgressLabel(safeTab, total)}
              </span>
            ) : null}
          </span>
        </div>

        <p className="text-[12.5px] leading-5 text-ink">{question.question}</p>
        <p className="text-[10.5px] leading-4 text-faint">
          {question.multiple ? 'Select one or more' : 'Select one'}
          {question.custom ? ' or type your own answer' : ''}
        </p>

        <div data-question-options className="space-y-1">
          {question.options.map((option) => {
            const optionPicked =
              picked.includes(option.label) && !(customActive && !question.multiple);
            return (
              <button
                key={option.label}
                type="button"
                role={question.multiple ? 'checkbox' : 'radio'}
                aria-checked={optionPicked}
                disabled={!!busy}
                data-question-option={option.label}
                data-picked={optionPicked ? 'true' : 'false'}
                onClick={() => chooseOption(option.label)}
                className={`flex w-full items-start gap-2 rounded-md border px-2 py-1.5 text-left transition-colors disabled:opacity-50 ${
                  optionPicked
                    ? 'border-accent/70 bg-accent/10'
                    : 'border-line bg-panel hover:border-accent/40 hover:bg-raised'
                }`}
              >
                <span
                  aria-hidden="true"
                  className={`mt-0.5 grid h-3.5 w-3.5 shrink-0 place-items-center border ${
                    question.multiple ? 'rounded-sm' : 'rounded-full'
                  } ${
                    optionPicked
                      ? 'border-accent bg-accent text-accent-ink'
                      : 'border-line-strong text-transparent'
                  }`}
                >
                  <Check className="h-2.5 w-2.5" aria-hidden="true" />
                </span>
                <span className="min-w-0 flex-1">
                  <span className="block text-[12px] font-medium leading-4 text-ink">
                    {option.label}
                  </span>
                  {option.description ? (
                    <span className="mt-0.5 block text-[11px] leading-4 text-muted">
                      {option.description}
                    </span>
                  ) : null}
                </span>
              </button>
            );
          })}
        </div>

        {question.custom ? (
          <div
            data-question-custom
            className={`flex items-start gap-2 rounded-md border px-2 py-1.5 ${
              customActive ? 'border-accent/70 bg-accent/10' : 'border-line bg-panel'
            }`}
          >
            <button
              type="button"
              role={question.multiple ? 'checkbox' : 'radio'}
              aria-checked={customActive}
              aria-label="Type your own answer"
              disabled={!!busy}
              data-question-custom-toggle
              onClick={toggleCustom}
              className={`mt-0.5 grid h-3.5 w-3.5 shrink-0 place-items-center border disabled:opacity-50 ${
                question.multiple ? 'rounded-sm' : 'rounded-full'
              } ${
                customActive
                  ? 'border-accent bg-accent text-accent-ink'
                  : 'border-line-strong text-transparent'
              }`}
            >
              <Check className="h-2.5 w-2.5" aria-hidden="true" />
            </button>
            <div className="min-w-0 flex-1">
              <span className="block text-[11px] font-medium leading-4 text-muted">
                Type your own answer
              </span>
              <input
                data-question-input
                value={customText}
                disabled={!!busy}
                onFocus={() => chooseCustom(customText, true)}
                onChange={(event) => chooseCustom(event.target.value, true)}
                placeholder="Type your own answer..."
                className="mt-1 w-full min-w-0 rounded-md border border-line bg-panel px-2 py-1 text-[12px] text-ink outline-none focus:border-line-strong disabled:opacity-50"
              />
            </div>
          </div>
        ) : null}

        <div className="flex items-center gap-1.5">
          <button
            type="button"
            data-question-reject
            disabled={!!busy}
            onClick={() => void settle('reject')}
            className="inline-flex items-center gap-1 rounded-md border border-line bg-panel px-2 py-1 text-[11px] text-muted transition-colors hover:text-err disabled:opacity-50"
          >
            {busy === 'reject' ? (
              <Loader2 className="h-3 w-3 animate-spin" aria-hidden="true" />
            ) : (
              <X className="h-3 w-3" aria-hidden="true" />
            )}
            Dismiss
          </button>
          <div className="ml-auto flex items-center gap-1.5">
            {safeTab > 0 ? (
              <button
                type="button"
                data-question-back
                disabled={!!busy}
                onClick={() => goTab(safeTab - 1)}
                className="inline-flex items-center gap-1 rounded-md border border-line bg-panel px-2 py-1 text-[11px] font-medium text-ink transition-colors hover:bg-raised disabled:opacity-50"
              >
                <ChevronLeft className="h-3 w-3" aria-hidden="true" />
                Back
              </button>
            ) : null}
            {isLast ? (
              <button
                type="button"
                data-question-submit
                disabled={!!busy}
                onClick={() => void settle('answer')}
                className="inline-flex items-center gap-1 rounded-md border border-accent bg-accent px-2.5 py-1 text-[11.5px] font-medium text-accent-ink transition-colors disabled:opacity-50"
              >
                {busy === 'answer' ? (
                  <Loader2 className="h-3 w-3 animate-spin" aria-hidden="true" />
                ) : null}
                Submit
              </button>
            ) : (
              <button
                type="button"
                data-question-next
                disabled={!!busy}
                onClick={() => goTab(safeTab + 1)}
                className="inline-flex items-center gap-1 rounded-md border border-accent/50 bg-accent/10 px-2.5 py-1 text-[11.5px] font-medium text-ink transition-colors hover:bg-accent/20 disabled:opacity-50"
              >
                Next
                <ChevronRight className="h-3 w-3" aria-hidden="true" />
              </button>
            )}
          </div>
        </div>
      </div>
      {error ? (
        <p role="alert" data-question-error className="mt-1 text-[11px] leading-4 text-err">
          {error}
        </p>
      ) : null}
    </div>
  );
}
