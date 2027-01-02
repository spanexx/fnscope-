import React from 'react';
import { AlertCircle, Bot, CheckCircle2 } from 'lucide-react';
import type { CuratedAgentEngine } from '../types/index';

export interface AgentsTabProps {
  entries: readonly CuratedAgentEngine[];
  opencodeMissing: boolean;
}

/** Agents tab: installed/curated engine catalog without a managed OpenCode installer. */
export default function AgentsTab({ entries, opencodeMissing }: AgentsTabProps) {
  return (
    <div className="space-y-3">
      {opencodeMissing ? (
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-md border border-accent/35 bg-accent/10 px-3 py-2.5">
          <div className="flex items-start gap-2.5">
            <Bot className="mt-0.5 h-4 w-4 shrink-0 text-accent" aria-hidden="true" />
            <div>
              <p className="text-[12.5px] font-medium text-ink">System OpenCode is not on PATH</p>
              <p className="mt-0.5 text-[11.5px] text-muted">
                Install OpenCode with your package manager or set FNSCOPE_OPENCODE_BIN to the
                existing system binary. fnscope does not download a managed OpenCode copy.
              </p>
            </div>
          </div>
        </div>
      ) : null}

      {entries.length > 0 ? (
        <ul className="divide-y divide-line/70 border-y border-line/70">
          {entries.map((entry) => {
            const caps = [
              entry.capabilities.streaming ? 'stream' : null,
              entry.capabilities.thoughts ? 'thoughts' : null,
              entry.capabilities.permissions ? 'approvals' : null,
              entry.capabilities.uiTools ? 'ui tools' : null,
              entry.capabilities.images ? 'vision' : null,
            ].filter((cap): cap is string => cap !== null);
            return (
              <li key={entry.id} className="py-3">
                <div className="flex items-start justify-between gap-2">
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <h4 className="truncate text-[13px] font-medium text-ink">
                        {entry.name}
                      </h4>
                      <span className="shrink-0 rounded border border-line bg-raised px-1.5 py-px font-mono text-[9.5px] text-faint">
                        {entry.curated ? 'curated' : 'custom'}
                      </span>
                      {caps.map((cap) => (
                        <span
                          key={cap}
                          className="rounded border border-line bg-raised px-1.5 py-0.5 font-mono text-[9.5px] text-muted"
                        >
                          {cap}
                        </span>
                      ))}
                    </div>
                    <p className="mt-1 text-[11.5px] leading-4 text-muted">{entry.description}</p>
                    <p className="mt-1 font-mono text-[10px] leading-4 text-faint">
                      {entry.available
                        ? entry.active
                          ? 'Active runtime'
                          : 'Available'
                        : entry.installHint}
                    </p>
                  </div>
                  {entry.available ? (
                    <CheckCircle2 className="mt-0.5 h-4 w-4 shrink-0 text-ok" aria-hidden="true" />
                  ) : (
                    <AlertCircle className="mt-0.5 h-4 w-4 shrink-0 text-faint" aria-hidden="true" />
                  )}
                </div>
              </li>
            );
          })}
        </ul>
      ) : (
        <p className="border-y border-line/70 py-3 text-[12px] text-muted">
          No engine catalog entries reported yet.
        </p>
      )}
    </div>
  );
}
