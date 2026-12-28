import React from 'react';
import { Check, Loader2, X } from 'lucide-react';
import { runStatusText } from '../invoke/invocation';
import type { InvocationVisual } from '../invoke/invocation';
import type { FnRecord } from '../types/index';

interface RunStatusProps {
  run?: InvocationVisual | null;
  fn: FnRecord;
  className?: string;
}

/** One compact live state pill shared by the header, drawer and raw view. */
export default function RunStatus({ run, fn, className = '' }: RunStatusProps) {
  if (!run || run.fnId !== fn.id) return null;
  const active = run.phase === 'running' || run.phase === 'revealing';
  const failed = run.phase === 'failed';
  const total = run.stepIds.length;
  const text = runStatusText(run, total);
  const tone = failed
    ? 'border-err/35 bg-err/10 text-err'
    : active
      ? 'border-accent/35 bg-accent/10 text-accent'
      : 'border-ok/35 bg-ok/10 text-ok';

  return (
    <span
      role="status"
      aria-live="polite"
      data-run-phase={run.phase}
      className={`inline-flex items-center gap-1 rounded-full border px-2 py-0.5 font-mono text-[10.5px] tabular-nums ${tone} ${className}`}
    >
      {active ? (
        <Loader2 className="h-3 w-3 animate-spin" aria-hidden="true" />
      ) : failed ? (
        <X className="h-3 w-3" aria-hidden="true" />
      ) : (
        <Check className="h-3 w-3" aria-hidden="true" />
      )}
      {text}
    </span>
  );
}
