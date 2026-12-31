import React, { useState } from 'react';
import { CheckCircle2, Loader2, PauseCircle, Play, Square } from 'lucide-react';
import type { ScopeEventStep } from './agentEvents';
import { continueStepLimit } from './orchestratorApi';
import { stepLimitHeadline } from './stepLimitModel';

/** Step-limit watcher notice: reviewing, auto-continued, paused Continue card or honest stop. */
export function StepLimitNotice({
  step,
  projectScopeId,
}: {
  step: ScopeEventStep;
  projectScopeId?: string;
}) {
  const [busy, setBusy] = useState(false);
  const [resuming, setResuming] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const notice = step.stepLimit;
  if (!notice) return null;
  if (notice.kind === 'review') {
    return (
      <li
        data-agent-event={step.kind}
        data-step-limit="review"
        className="my-1 flex items-center gap-1.5 px-1 py-0.5 text-[11.5px] text-muted"
      >
        <Loader2 className="h-3 w-3 shrink-0 animate-spin text-accent motion-reduce:animate-none" aria-hidden="true" />
        <span>{stepLimitHeadline(notice)}</span>
      </li>
    );
  }
  if (notice.kind === 'continued') {
    return (
      <li
        data-agent-event={step.kind}
        data-step-limit="continued"
        className="my-1 flex items-center gap-1.5 px-1 py-0.5 text-[11.5px] text-muted"
      >
        <CheckCircle2 className="h-3 w-3 shrink-0 text-accent" aria-hidden="true" />
        <span>{stepLimitHeadline(notice)}</span>
      </li>
    );
  }
  if (notice.kind === 'stopped') {
    return (
      <li
        data-agent-event={step.kind}
        data-step-limit="stopped"
        className="my-1 rounded-lg border border-line bg-surface/60 px-2.5 py-2"
      >
        <div className="flex items-center gap-1.5 text-[10.5px] font-semibold uppercase tracking-[0.08em] text-muted">
          <Square className="h-3 w-3 shrink-0" aria-hidden="true" />
          <span>Step limit reached</span>
        </div>
        <p data-step-limit-detail className="mt-1 whitespace-pre-wrap break-words text-[12.5px] leading-5 text-ink">
          {stepLimitHeadline(notice)}
        </p>
        <p data-step-limit-unavailable className="mt-1 text-[11.5px] leading-4 text-muted">
          Continue is unavailable at the hard cap. Start a new request if more work is needed.
        </p>
      </li>
    );
  }
  const onContinue = async () => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      await continueStepLimit(projectScopeId ?? '', notice.scopeId || undefined);
      setResuming(true);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(false);
    }
  };
  return (
    <li
      data-agent-event={step.kind}
      data-step-limit="paused"
      className="my-1 rounded-lg border border-line bg-surface/60 px-2.5 py-2"
    >
      <div className="flex items-center gap-1.5 text-[10.5px] font-semibold uppercase tracking-[0.08em] text-muted">
        <PauseCircle className="h-3 w-3 shrink-0" aria-hidden="true" />
        <span>Progress check paused</span>
      </div>
      <p data-step-limit-detail className="mt-1 whitespace-pre-wrap break-words text-[12.5px] leading-5 text-ink">
        {stepLimitHeadline(notice)}
      </p>
      {resuming ? (
        <p data-step-limit-resuming className="mt-2 flex items-center gap-1.5 text-[12px] text-muted">
          <Loader2 className="h-3 w-3 shrink-0 animate-spin motion-reduce:animate-none" aria-hidden="true" />
          <span>Continuing the same turn…</span>
        </p>
      ) : (
        <button
          type="button"
          data-step-limit-continue
          disabled={busy}
          onClick={() => void onContinue()}
          className="mt-2 inline-flex items-center gap-1.5 rounded-md border border-accent/50 bg-accent/10 px-2.5 py-1 text-[12px] font-medium text-ink hover:bg-accent/20 disabled:cursor-not-allowed disabled:opacity-60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40"
        >
          {busy ? <Loader2 className="h-3 w-3 animate-spin" aria-hidden="true" /> : <Play className="h-3 w-3" aria-hidden="true" />}
          <span>{busy ? 'Continuing…' : 'Continue'}</span>
        </button>
      )}
      {error ? (
        <p data-step-limit-error role="alert" className="mt-1.5 text-[11.5px] leading-4 text-err">
          {error}
        </p>
      ) : null}
    </li>
  );
}
