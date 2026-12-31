import React from 'react';
import type { SubagentRailRow, SubagentRailSummary } from './subagentRail';

/**
 * Read-only list body for the rail's Active subagents card. Purely renders the
 * projected rows; fetching, section bounds and scrolling stay with the rail.
 */
export default function ActiveSubagents({
  summary,
}: {
  summary: SubagentRailSummary;
}) {
  if (!summary.visible.length) {
    return (
      <p data-active-subagents-empty className="text-[11.5px] leading-4 text-faint">
        No active subagents.
      </p>
    );
  }
  return (
    <div data-active-subagents className="min-w-0">
      <ul className="space-y-1.5">
        {summary.visible.map((row: SubagentRailRow) => {
          const running = row.status === 'running' || row.status === 'working' || row.status === 'active';
          const detail = [row.status, row.scopeId, row.detail].filter(Boolean).join(' \u00b7 ');
          return (
            <li
              key={row.id}
              data-subagent-row={row.id}
              data-subagent-status={row.status}
              className="min-w-0"
            >
              <div className="flex min-w-0 items-start gap-1.5">
                <span
                  className={`mt-[5px] h-1.5 w-1.5 shrink-0 rounded-full ${
                    running ? 'animate-pulse bg-accent motion-reduce:animate-none' : 'bg-faint'
                  }`}
                  aria-hidden="true"
                />
                <span className="min-w-0 flex-1">
                  <span
                    className="block truncate text-[12px] leading-[1.45] text-muted"
                    title={row.name}
                  >
                    {row.name}
                  </span>
                  <span
                    data-subagent-detail
                    className="block truncate font-mono text-[10px] leading-4 text-faint"
                    title={detail}
                  >
                    {detail}
                  </span>
                </span>
              </div>
            </li>
          );
        })}
      </ul>
      {summary.hiddenCount > 0 ? (
        <p
          data-subagent-overflow
          className="mt-1 font-mono text-[10px] leading-4 text-faint"
        >
          +{summary.hiddenCount} more active
        </p>
      ) : null}
    </div>
  );
}
