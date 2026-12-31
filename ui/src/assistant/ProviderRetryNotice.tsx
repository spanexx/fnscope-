import React from 'react';
import { CheckCircle2, Loader2 } from 'lucide-react';
import type { ScopeEventStep } from './agentEvents';

/**
 * Subtle live row for transient provider waits: OpenCode-like attempt/reason
 * feedback while retrying, then a quiet reconnected marker.
 */
export default function ProviderRetryNotice({ step }: { step: ScopeEventStep }) {
  const retry = step.retry;
  if (!retry) return null;
  if (retry.phase === 'resolved') {
    return (
      <li
        data-agent-event={step.kind}
        data-provider-retry="resolved"
        role="status"
        className="my-1 flex items-center gap-1.5 px-1 py-0.5 text-[11.5px] text-muted"
      >
        <CheckCircle2 className="h-3 w-3 shrink-0 text-ok" aria-hidden="true" />
        <span>{retry.label}</span>
      </li>
    );
  }
  return (
    <li
      data-agent-event={step.kind}
      data-provider-retry="waiting"
      role="status"
      className="my-1 flex min-w-0 items-start gap-1.5 rounded-md border border-warn/25 bg-warn/5 px-2 py-1 text-[11.5px] text-muted"
    >
      <Loader2
        className="mt-0.5 h-3 w-3 shrink-0 animate-spin text-warn motion-reduce:animate-none"
        aria-hidden="true"
      />
      <span className="min-w-0 flex-1">
        <span className="block font-medium text-ink">Connection interrupted</span>
        <span data-provider-retry-detail className="block break-words font-mono text-[10.5px] leading-4 text-muted">
          {retry.label}
        </span>
      </span>
    </li>
  );
}
