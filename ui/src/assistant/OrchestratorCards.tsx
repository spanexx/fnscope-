import React, { useEffect, useMemo, useState } from 'react';
import { ChevronRight, Clock, HelpCircle, Loader2, RotateCcw, Trash2, Users } from 'lucide-react';
import type { ScopeDescriptor } from '../api';
import type { ScopeEventStep } from './agentEvents';
import CodeRunCard from './CodeRunCard';
import {
  answerOrchestratorQuestion,
  cancelOrchestratorWait,
  discardSuspendedTurn,
  fetchOrchestratorQuestions,
  fetchOrchestratorWaits,
  fetchSuspendedTurns,
  resumeSuspendedTurn,
  type OrchestratorQuestion,
  type OrchestratorWait,
  type SuspendedTurn,
} from './orchestratorApi';
import { groupSuspendedTurns } from './suspendedTurns';

function safeRecord(value: unknown): Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
}

function safeText(value: unknown): string {
  return typeof value === 'string' ? value : '';
}

/** Structured user questions: options plus free text; answers resume the session. */
export function PendingQuestionsPanel({ scope }: { scope: ScopeDescriptor | null }) {
  const [questions, setQuestions] = useState<OrchestratorQuestion[]>([]);
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const [busyId, setBusyId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const scopeId = scope?.id ?? '';

  useEffect(() => {
    if (!scope || scope.compatibility) {
      setQuestions([]);
      return undefined;
    }
    const controller = new AbortController();
    const load = () => {
      fetchOrchestratorQuestions(scope, controller.signal)
        .then((rows) => {
          if (!controller.signal.aborted) setQuestions(rows.filter((row) => row.status === 'pending'));
        })
        .catch(() => {
          // Older servers lack the route; the panel simply stays hidden.
        });
    };
    load();
    const timer = window.setInterval(load, 4000);
    return () => {
      controller.abort();
      window.clearInterval(timer);
    };
  }, [scopeId, scope?.compatibility]);

  const pending = useMemo(() => questions.filter((row) => row.status === 'pending'), [questions]);
  if (!scope || !pending.length) return null;

  const submit = async (question: OrchestratorQuestion, answer: string, choice?: string) => {
    const trimmed = answer.trim();
    if (!trimmed && !choice) return;
    setBusyId(question.id);
    setError(null);
    try {
      await answerOrchestratorQuestion(scope, question.id, trimmed, choice);
      setQuestions((rows) => rows.filter((row) => row.id !== question.id));
      setDrafts((rows) => ({ ...rows, [question.id]: '' }));
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusyId(null);
    }
  };

  return (
    <div
      data-pending-questions
      className="assistant-col shrink-0 border-t border-accent/25 bg-accent/[0.04] px-3 py-2"
    >
      {pending.map((question) => {
        const draft = drafts[question.id] ?? '';
        const busy = busyId === question.id;
        return (
          <div key={question.id} data-question-card={question.id} className="space-y-1.5">
            <div className="flex items-center gap-1.5 text-[11px] font-medium uppercase tracking-[0.08em] text-accent">
              <HelpCircle className="h-3 w-3" aria-hidden="true" />
              {question.question.header || 'Question'}
            </div>
            <p className="text-[12.5px] leading-5 text-ink">{question.question.question}</p>
            {question.question.options?.length ? (
              <div className="flex flex-wrap gap-1.5" data-question-options>
                {question.question.options.map((option) => (
                  <button
                    key={option.label}
                    type="button"
                    disabled={busy}
                    data-question-option={option.label}
                    title={option.description || option.label}
                    onClick={() => void submit(question, option.label, option.label)}
                    className="rounded-md border border-accent/40 bg-accent/10 px-2 py-1 text-[11.5px] font-medium text-ink transition-colors hover:bg-accent/20 disabled:opacity-50"
                  >
                    {option.label}
                  </button>
                ))}
              </div>
            ) : null}
            <div className="flex gap-1.5">
              <input
                data-question-input
                value={draft}
                disabled={busy}
                onChange={(event) =>
                  setDrafts((rows) => ({ ...rows, [question.id]: event.target.value }))
                }
                onKeyDown={(event) => {
                  if (event.key === 'Enter') void submit(question, draft);
                }}
                placeholder="Type your own answer..."
                className="min-w-0 flex-1 rounded-md border border-line bg-panel px-2 py-1 text-[12px] text-ink outline-none focus:border-line-strong"
              />
              <button
                type="button"
                disabled={busy || !draft.trim()}
                data-question-submit
                onClick={() => void submit(question, draft)}
                className="rounded-md border border-accent bg-accent px-2.5 py-1 text-[11.5px] font-medium text-accent-ink disabled:opacity-50"
              >
                {busy ? <Loader2 className="h-3 w-3 animate-spin" aria-hidden="true" /> : 'Send'}
              </button>
            </div>
          </div>
        );
      })}
      {error ? (
        <p role="alert" className="mt-1 text-[11px] leading-4 text-err">
          {error}
        </p>
      ) : null}
    </div>
  );
}

/** Compact strip of active persistent waits with one-click cancel. */
export function WaitStrip({ scope }: { scope: ScopeDescriptor | null }) {
  const [waits, setWaits] = useState<OrchestratorWait[]>([]);
  const scopeId = scope?.id ?? '';
  useEffect(() => {
    if (!scope || scope.compatibility) {
      setWaits([]);
      return undefined;
    }
    const controller = new AbortController();
    const load = () => {
      fetchOrchestratorWaits(scope, controller.signal)
        .then((rows) => {
          if (!controller.signal.aborted) setWaits(rows);
        })
        .catch(() => {});
    };
    load();
    const timer = window.setInterval(load, 5000);
    return () => {
      controller.abort();
      window.clearInterval(timer);
    };
  }, [scopeId, scope?.compatibility]);
  if (!scope || !waits.length) return null;
  return (
    <div
      data-wait-strip
      className="assistant-col flex shrink-0 flex-wrap items-center gap-1 border-t border-line/70 px-3 py-1.5"
    >
      <span className="inline-flex items-center gap-1 font-mono text-[9.5px] uppercase tracking-[0.1em] text-faint">
        <Clock className="h-3 w-3" aria-hidden="true" />
        Waiting
      </span>
      {waits.map((wait) => (
        <span
          key={wait.waitId}
          data-wait-chip={wait.kind}
          title={`${wait.waitId}${wait.dueAt ? ` Â· due ${wait.dueAt}` : ''}`}
          className="inline-flex items-center gap-1 rounded-full border border-line bg-panel px-1.5 py-0.5 font-mono text-[10px] text-muted"
        >
          {wait.kind}
          <button
            type="button"
            aria-label={`Cancel ${wait.kind} wait`}
            onClick={() => {
              void cancelOrchestratorWait(scope, wait.waitId).then(() =>
                setWaits((rows) => rows.filter((row) => row.waitId !== wait.waitId))
              );
            }}
            className="rounded p-0.5 text-faint hover:text-err"
          >
            <Trash2 className="h-2.5 w-2.5" aria-hidden="true" />
          </button>
        </span>
      ))}
    </div>
  );
}

/** Parked turns from a restart: explicit Resume or Discard, never auto-run. */
export function SuspendedTurnsCard({ scope }: { scope: ScopeDescriptor | null }) {
  const [turns, setTurns] = useState<SuspendedTurn[]>([]);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const scopeId = scope?.id ?? '';
  useEffect(() => {
    if (!scope || scope.compatibility) {
      setTurns([]);
      return undefined;
    }
    const controller = new AbortController();
    fetchSuspendedTurns(scope, controller.signal)
      .then((rows) => {
        if (!controller.signal.aborted) setTurns(rows);
      })
      .catch(() => {});
    return () => controller.abort();
  }, [scopeId, scope?.compatibility]);
  const groups = useMemo(() => groupSuspendedTurns(turns), [turns]);
  if (!scope || !groups.length) return null;
  const act = async (group: (typeof groups)[number], resume: boolean) => {
    const primary = group.primary;
    setBusyId(primary.id);
    setError(null);
    const removed = new Set<string>();
    try {
      if (resume) {
        await resumeSuspendedTurn(scope, primary.id);
        removed.add(primary.id);
        // Duplicate parked rows are superseded by the resumed representative.
        for (const extra of group.turns.slice(1)) {
          await discardSuspendedTurn(scope, extra.id).catch(() => undefined);
          removed.add(extra.id);
        }
      } else {
        let firstError: unknown = null;
        for (const turn of group.turns) {
          try {
            await discardSuspendedTurn(scope, turn.id);
            removed.add(turn.id);
          } catch (caught) {
            firstError = firstError ?? caught;
          }
        }
        if (firstError) throw firstError;
      }
      setTurns((rows) => rows.filter((row) => !removed.has(row.id)));
    } catch (caught) {
      if (removed.size) {
        setTurns((rows) => rows.filter((row) => !removed.has(row.id)));
      }
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusyId(null);
    }
  };
  return (
    <div
      data-suspended-turns
      className="assistant-col max-h-48 shrink-0 overflow-y-auto border-t border-warn/35 bg-warn/10 px-3 py-2"
    >
      <div className="flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-[0.08em] text-warn">
        <RotateCcw className="h-3 w-3" aria-hidden="true" />
        Interrupted by restart
      </div>
      <div className="mt-1 space-y-1.5">
        {groups.map((group) => {
          const turn = group.primary;
          return (
            <div
              key={group.key}
              data-suspended-turn={turn.id}
              data-suspended-turn-count={group.turns.length}
              className="text-[11.5px] leading-4"
            >
              <div className="flex flex-wrap items-center gap-1.5">
                <span className="font-mono text-[10px] text-muted">{turn.id}</span>
                <span className="rounded border border-line bg-panel px-1 font-mono text-[9px] uppercase text-faint">
                  {turn.ownerKind}
                </span>
                <span className="text-faint">{turn.resumeMode || 'confirm_then_continue'}</span>
                {group.turns.length > 1 ? (
                  <span
                    data-suspended-group-count
                    className="rounded-full border border-warn/40 bg-panel px-1.5 font-mono text-[9px] text-warn"
                  >
                    {group.turns.length} parked
                  </span>
                ) : null}
              </div>
              {turn.checkpointSummary ? (
                <p className="mt-0.5 text-muted">{turn.checkpointSummary}</p>
              ) : null}
              <div className="mt-1 flex gap-1.5">
                <button
                  type="button"
                  disabled={busyId === turn.id}
                  data-resume-turn={turn.id}
                  onClick={() => void act(group, true)}
                  className="rounded-md border border-accent bg-accent px-2 py-0.5 text-[10.5px] font-medium text-accent-ink disabled:opacity-50"
                >
                  Resume
                </button>
                <button
                  type="button"
                  disabled={busyId === turn.id}
                  data-discard-turn={turn.id}
                  onClick={() => void act(group, false)}
                  className="inline-flex items-center gap-1 rounded-md border border-line bg-panel px-2 py-0.5 text-[10.5px] text-muted hover:text-err disabled:opacity-50"
                >
                  <Trash2 className="h-2.5 w-2.5" aria-hidden="true" />
                  Discard
                </button>
              </div>
            </div>
          );
        })}
      </div>
      {error ? (
        <p role="alert" className="mt-1 text-[11px] text-err">
          {error}
        </p>
      ) : null}
    </div>
  );
}

/** Dedicated card for wait/question/sub-agent tool observations. */
export function OrchestratorToolCard({ step }: { step: ScopeEventStep }) {
  const tool = step.tool ?? '';
  const isCode = tool === 'code.run' || tool === 'code_run';
  if (
    !isCode &&
    !tool.startsWith('wait.') &&
    !tool.startsWith('agent.') &&
    tool !== 'question.ask'
  ) {
    return null;
  }
  let parsed: Record<string, unknown> = {};
  try {
    parsed = safeRecord(JSON.parse(step.output || '{}'));
  } catch {
    parsed = {};
  }
  if (isCode) return <CodeRunCard step={step} parsed={parsed} />;
  const question = safeRecord(parsed.question);
  const session = safeRecord(parsed.session);
  const messages = Array.isArray(parsed.messages) ? parsed.messages : [];
  const title = safeText(question.question) || step.label;
  const isAgent = tool.startsWith('agent.');
  const isQuestion = tool === 'question.ask';
  const detail =
    safeText(parsed.summary) ||
    (isAgent
      ? `${safeText(session.label) || safeText(parsed.sessionId) || safeText(parsed.sessionId)} Â· ${safeText(parsed.status) || safeText(session.status) || 'running'}`
      : safeText(parsed.kind) || safeText(parsed.waitId) || step.detail || '');
  return (
    <li
      data-orchestrator-card={tool}
      data-event-state={step.state}
      className="my-1 rounded-lg border border-line/80 bg-panel/60 px-2 py-1.5"
    >
      <details className="group">
        <summary className="flex cursor-pointer list-none select-none items-start gap-1.5 [&::-webkit-details-marker]:hidden">
          <ChevronRight
            className="mt-0.5 h-3 w-3 shrink-0 text-faint transition-transform group-open:rotate-90"
            aria-hidden="true"
          />
          {isAgent ? (
            <Users className="mt-0.5 h-3 w-3 shrink-0 text-accent" aria-hidden="true" />
          ) : isQuestion ? (
            <HelpCircle className="mt-0.5 h-3 w-3 shrink-0 text-accent" aria-hidden="true" />
          ) : (
            <Clock className="mt-0.5 h-3 w-3 shrink-0 text-accent" aria-hidden="true" />
          )}
          <span className="min-w-0 flex-1">
            <span className="block text-[12px] font-medium text-ink">{title}</span>
            <span className="block font-mono text-[10px] text-faint">
              {tool}
              {detail ? ` Â· ${detail}` : ''}
              {isAgent && messages.length ? ` Â· ${messages.length} messages` : ''}
            </span>
            {question.options && Array.isArray(question.options) && question.options.length ? (
              <span className="mt-1 flex flex-wrap gap-1">
                {question.options.slice(0, 6).map((option, index) => {
                  const label = safeText(safeRecord(option).label);
                  return label ? (
                    <span
                      key={index}
                      className="rounded border border-line bg-surface px-1.5 py-0.5 text-[10.5px] text-muted"
                    >
                      {label}
                    </span>
                  ) : null;
                })}
              </span>
            ) : null}
          </span>
        </summary>
        <pre className="mt-1.5 max-h-44 overflow-auto overscroll-contain whitespace-pre-wrap break-words border-l border-line/70 pl-2 font-mono text-[10.5px] leading-4 text-muted">
          {step.output || step.detail || 'No output yet.'}
        </pre>
      </details>
    </li>
  );
}
