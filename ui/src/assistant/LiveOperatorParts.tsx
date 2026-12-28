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
