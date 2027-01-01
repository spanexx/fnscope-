import React, { useCallback, useEffect, useMemo, useState } from 'react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { AlertCircle, Check, Flag, Loader2, X } from 'lucide-react';
import {
  approveGoalRevision,
  fetchGoalDetail,
  fetchGoals,
  rejectGoalRevision,
} from '../api';
import type { ScopeDescriptor } from '../types/index';
import type { GoalDetailResult } from './goals';
import { goalRevisionMarkdown, pendingGoalRevisions } from './goalReview';

interface GoalInspectorProps {
  scope: ScopeDescriptor;
  /** True while the open GOAL.md buffer has unsaved user edits. */
  dirty: boolean;
  /** Reloads the open editor from disk after approval changes GOAL.md. */
  onChanged?: () => void;
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/**
 * Structured goal review panel shown above the GOAL.md editor. The goal lives
 * on disk, but agent edits still arrive as proposed revisions that only the
 * human can approve or reject here.
 */
export default function GoalInspector({ scope, dirty, onChanged }: GoalInspectorProps) {
  const [detail, setDetail] = useState<GoalDetailResult | null>(null);
  const [loading, setLoading] = useState(true);
  const [busyRevision, setBusyRevision] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const load = useCallback(
    async (signal?: AbortSignal) => {
      setLoading(true);
      try {
        const listed = await fetchGoals(scope, signal);
        const goalId = listed.state.activeGoalId || listed.goals[0]?.id || null;
        const next = goalId ? await fetchGoalDetail(scope, goalId, signal) : null;
        if (signal?.aborted) return;
        setDetail(next);
        setError(null);
      } catch (caught) {
        if (signal?.aborted) return;
        setError(errorMessage(caught));
      } finally {
        if (!signal?.aborted) setLoading(false);
      }
    },
    [scope]
  );

  useEffect(() => {
    const controller = new AbortController();
    void load(controller.signal);
    return () => controller.abort();
  }, [load]);

  useEffect(() => {
    const refresh = () => void load();
    window.addEventListener('fnscope:context-library-changed', refresh);
    window.addEventListener('fnscope:source-control-changed', refresh);
    return () => {
      window.removeEventListener('fnscope:context-library-changed', refresh);
      window.removeEventListener('fnscope:source-control-changed', refresh);
    };
  }, [load]);

  const goal = detail?.goal ?? null;
  const pending = useMemo(
    () => pendingGoalRevisions(detail?.revisions ?? []),
    [detail]
  );

  async function decide(revision: number, decision: 'approve' | 'reject') {
    if (!goal || busyRevision !== null || dirty) return;
    setBusyRevision(revision);
    setError(null);
    setNotice(null);
    try {
      if (decision === 'approve') {
        await approveGoalRevision(scope, goal.id, revision);
        setNotice(`Approved revision ${revision}. GOAL.md is now live.`);
        onChanged?.();
      } else {
        await rejectGoalRevision(scope, goal.id, revision);
        setNotice(`Rejected revision ${revision}. GOAL.md is unchanged.`);
      }
      await load();
      window.dispatchEvent(new CustomEvent('fnscope:context-library-changed'));
      window.dispatchEvent(new CustomEvent('fnscope:source-control-changed'));
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusyRevision(null);
    }
  }

  if (loading && !detail) {
    return (
      <section
        data-goal-inspector
        className="flex shrink-0 items-center gap-2 border-b border-line bg-panel/70 px-3 py-2 text-[11.5px] text-muted"
      >
        <Loader2 className="h-3 w-3 animate-spin text-accent motion-reduce:animate-none" aria-hidden="true" />
        Reading goal revision and pending approvals…
      </section>
    );
  }

  if (!goal) {
    return (
      <section
        data-goal-inspector
        data-goal-inspector-empty
        className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line bg-panel/70 px-3 py-2 text-[11.5px] text-muted"
      >
        <Flag className="h-3.5 w-3.5 text-accent" aria-hidden="true" />
        <span className="font-medium text-ink">Goal</span>
        <span>
          No approved goal yet. Saving this file adopts it as the project goal.
        </span>
        {error ? <span className="text-err">{error}</span> : null}
      </section>
    );
  }

  return (
    <section
      data-goal-inspector
      data-goal-id={goal.id}
      className="max-h-[46%] shrink-0 overflow-y-auto border-b border-line bg-panel/70 px-3 py-2"
    >
      <div className="flex min-w-0 flex-wrap items-center gap-2">
        <Flag className="h-3.5 w-3.5 shrink-0 text-accent" aria-hidden="true" />
        <span className="text-[11px] font-semibold uppercase tracking-[0.12em] text-muted">
          Goal
        </span>
        <span className="min-w-0 truncate text-[12.5px] font-medium text-ink" title={goal.title}>
          {goal.title}
        </span>
        <span className="rounded border border-ok/35 bg-ok/10 px-1.5 py-0.5 font-mono text-[10px] text-ok">
          revision {goal.revision} · approved
        </span>
        {pending.length ? (
          <span
            data-goal-pending-count
            className="rounded border border-warn/45 bg-warn/10 px-1.5 py-0.5 font-mono text-[10px] text-warn"
          >
            {pending.length} pending approval
          </span>
        ) : (
          <span className="font-mono text-[10px] text-faint">GOAL.md on disk</span>
        )}
      </div>

      {dirty ? (
        <p className="mt-1.5 text-[11px] text-warn">
          Save or discard your manual GOAL.md edits before approving a proposed revision.
        </p>
      ) : null}
      {error ? (
        <p role="alert" className="mt-1.5 flex items-center gap-1.5 text-[11.5px] text-err">
          <AlertCircle className="h-3 w-3 shrink-0" aria-hidden="true" />
          {error}
        </p>
      ) : null}
      {notice ? (
        <p className="mt-1.5 flex items-center gap-1.5 text-[11.5px] text-ok">
          <Check className="h-3 w-3 shrink-0" aria-hidden="true" />
          {notice}
        </p>
      ) : null}

      {pending.length ? (
        <div className="mt-2 space-y-2">
          {pending.map((revision) => (
            <article
              key={revision.id || revision.revision}
              data-goal-proposal={revision.revision}
              className="rounded-lg border border-warn/35 bg-bg px-3 py-2"
            >
              <div className="flex min-w-0 flex-wrap items-center gap-2">
                <span className="rounded border border-warn/40 bg-warn/10 px-1.5 py-0.5 font-mono text-[10px] text-warn">
                  Proposed revision {revision.revision}
                </span>
                <span className="font-mono text-[10px] text-faint">
                  {revision.author || 'agent'}
                  {revision.createdAt ? ` · ${revision.createdAt.slice(0, 19).replace('T', ' ')}` : ''}
                </span>
                <span className="ml-auto flex items-center gap-1.5">
                  <button
                    type="button"
                    data-goal-reject={revision.revision}
                    disabled={busyRevision !== null || dirty}
                    onClick={() => void decide(revision.revision, 'reject')}
                    title="Reject this proposed goal revision; GOAL.md stays unchanged"
                    className="inline-flex items-center gap-1 rounded-md border border-line bg-panel px-2 py-1 text-[11.5px] font-medium text-muted transition-colors hover:border-line-strong hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-50"
                  >
                    {busyRevision === revision.revision ? (
                      <Loader2 className="h-3 w-3 animate-spin" aria-hidden="true" />
                    ) : (
                      <X className="h-3 w-3" aria-hidden="true" />
                    )}
                    Reject
                  </button>
                  <button
                    type="button"
                    data-goal-approve={revision.revision}
                    disabled={busyRevision !== null || dirty}
                    onClick={() => void decide(revision.revision, 'approve')}
                    title="Approve this revision and write it to GOAL.md"
                    className="inline-flex items-center gap-1 rounded-md border border-accent/45 bg-accent/15 px-2 py-1 text-[11.5px] font-medium text-accent transition-colors hover:bg-accent/25 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-50"
                  >
                    {busyRevision === revision.revision ? (
                      <Loader2 className="h-3 w-3 animate-spin" aria-hidden="true" />
                    ) : (
                      <Check className="h-3 w-3" aria-hidden="true" />
                    )}
                    Approve
                  </button>
                </span>
              </div>
              {revision.note ? (
                <p className="mt-1.5 whitespace-pre-wrap text-[12px] leading-5 text-muted">
                  {revision.note}
                </p>
              ) : null}
              <details className="mt-1.5 text-[11.5px] text-muted">
                <summary className="cursor-pointer select-none text-accent hover:underline">
                  Preview proposed GOAL.md
                </summary>
                <div
                  data-goal-proposal-preview={revision.revision}
                  className="assistant-markdown mt-2 max-h-56 overflow-y-auto rounded border border-line bg-surface px-3 py-2"
                >
                  <ReactMarkdown remarkPlugins={[remarkGfm]}>
                    {goalRevisionMarkdown(revision)}
                  </ReactMarkdown>
                </div>
              </details>
            </article>
          ))}
        </div>
      ) : (
        <p className="mt-1.5 text-[11.5px] text-faint">
          No pending revisions. Agent goal edits appear here for approval before GOAL.md changes.
        </p>
      )}
    </section>
  );
}
