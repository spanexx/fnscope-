import React from 'react';
import { Check, Loader2, ShieldAlert, XCircle } from 'lucide-react';
import type { LiveStatus } from './liveStatus';

/** One icon that matches the live phase, reused by the ticker and the badge. */
export function StatusIcon({ status }: { status: LiveStatus }) {
  if (status.phase === 'approval') {
    return <ShieldAlert className="h-3 w-3 shrink-0 text-warn" aria-hidden="true" />;
  }
  if (status.phase === 'issues') {
    return <XCircle className="h-3 w-3 shrink-0 text-err" aria-hidden="true" />;
  }
  if (status.sealed) {
    return <Check className="h-3 w-3 shrink-0 text-ok" aria-hidden="true" />;
  }
  return (
    <Loader2
      className="h-3 w-3 shrink-0 animate-spin text-accent motion-reduce:animate-none"
      aria-hidden="true"
    />
  );
}

/** One task row in the mini-peek, identical to the drawer's checklist. */
export function PeekTask({ task }: { task: NonNullable<LiveStatus['tasks']>[number] }) {
  return (
    <li className="flex min-w-0 items-start gap-1.5 text-[12px] leading-[1.5]">
      {task.status === 'completed' ? (
        <Check className="mt-0.5 h-3 w-3 shrink-0 text-ok" aria-hidden="true" />
      ) : task.status === 'in_progress' ? (
        <Loader2
          className="mt-0.5 h-3 w-3 shrink-0 animate-spin text-accent motion-reduce:animate-none"
          aria-hidden="true"
        />
      ) : (
        <span
          className="mt-[5px] h-2 w-2 shrink-0 rounded-sm border border-faint"
          aria-hidden="true"
        />
      )}
      <span
        className={
          task.status === 'completed'
            ? 'min-w-0 break-words text-faint line-through'
            : 'min-w-0 break-words text-muted'
        }
      >
        {task.title}
      </span>
    </li>
  );
}

/** Compact live progress popover: scope label, task checklist and recent events. */
export function HudPeekCard({ ticker }: { ticker: LiveStatus }) {
  return (
    <div
      data-live-peek
      role="dialog"
      aria-label={`Live progress for ${ticker.scopeId}`}
      className="rounded-xl border border-line/80 bg-surface/95 px-2.5 py-2 text-ink shadow-[0_10px_30px_rgba(0,0,0,0.24)] backdrop-blur"
    >
      <div className="mb-1.5 flex items-center gap-1.5">
        <StatusIcon status={ticker} />
        <span className="font-mono text-[11.5px] text-faint">#{ticker.scopeId}</span>
        <span className="min-w-0 flex-1 truncate text-[12px] font-medium text-ink">
          {ticker.label}
        </span>
      </div>
      {ticker.tasks.length ? (
        <ul aria-label="Live tasks" className="mb-1.5 max-h-40 space-y-0.5 overflow-y-auto overscroll-contain">
          {ticker.tasks.map((task) => (
            <PeekTask key={task.id} task={task} />
          ))}
        </ul>
      ) : null}
      {ticker.recent.length ? (
        <ul
          aria-label="Latest events"
          className="space-y-1 border-t border-line/60 pt-1.5"
        >
          {ticker.recent.map((step) => (
            <li key={step.id} data-peek-step={step.state} className="flex min-w-0 items-start gap-1.5 text-[11.5px] leading-[1.5]">
              <span className="mt-[5px] h-1.5 w-1.5 shrink-0 rounded-full bg-faint" aria-hidden="true" />
              <span className="min-w-0 break-words text-muted">
                <span className="font-medium text-ink">{step.label}</span>
                {step.summary || step.detail ? (
                  <span className="text-faint">
                    {' '}
                    {'\u00b7'} {step.summary || step.detail.split('\n')[0]}
                  </span>
                ) : null}
              </span>
            </li>
          ))}
        </ul>
      ) : null}
    </div>
  );
}
