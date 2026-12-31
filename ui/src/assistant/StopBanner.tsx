import React from 'react';
import { XCircle } from 'lucide-react';
import type { ScopeEventStep } from './agentEvents';

/** Engine stop error card: provider/quota failures read as a banner, not a tool row. */
export function StopBanner({ step }: { step: ScopeEventStep }) {
  const detail = (step.detail ?? '').trim() || 'The assistant stopped before finishing.';
  return (
    <li
      data-agent-event={step.kind}
      data-event-state={step.state}
      data-stop-banner
      className="my-1 rounded-lg border border-err/40 bg-err/10 px-2.5 py-2"
    >
      <div className="flex items-center gap-1.5 text-[10.5px] font-semibold uppercase tracking-[0.08em] text-err">
        <XCircle className="h-3 w-3 shrink-0" aria-hidden="true" />
        <span>Stopped</span>
      </div>
      <p
        data-stop-detail
        className="mt-1 whitespace-pre-wrap break-words text-[12.5px] leading-5 text-ink"
      >
        {detail}
      </p>
    </li>
  );
}
