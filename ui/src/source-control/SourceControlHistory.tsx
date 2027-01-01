import React from 'react';
import { ChevronRight } from 'lucide-react';
import type { HistoryRow } from './sourceControlModel';

interface SourceControlHistoryProps {
  rows: HistoryRow[];
  /** Open the matching Changes row (or switch tabs when no row matches). */
  onOpen: (row: HistoryRow) => void;
}

/** Clickable source-control timeline that jumps back into the Changes tab. */
export default function SourceControlHistory({ rows, onOpen }: SourceControlHistoryProps) {
  if (rows.length === 0) {
    return (
      <p className="rounded-xl border border-dashed border-line p-4 text-center text-[12px] text-muted">
        No source control history yet.
      </p>
    );
  }
  return (
    <div className="space-y-2">
      {rows.map((row) => (
        <button
          key={row.id}
          type="button"
          data-source-control-history-row={row.tone}
          data-history-id={row.id}
          onClick={() => onOpen(row)}
          className="flex w-full items-start gap-3 rounded-lg border border-line bg-bg px-3 py-2 text-left transition-colors hover:border-line-strong hover:bg-raised/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
        >
          <span
            className={`mt-1 h-2 w-2 shrink-0 rounded-full ${
              row.tone === 'artifact' ? 'bg-accent' : 'bg-info'
            }`}
          />
          <span className="min-w-0 flex-1">
            <span className="block truncate text-[12.5px] text-ink">{row.title}</span>
            <span className="mt-0.5 block truncate text-[11px] text-muted">{row.detail}</span>
          </span>
          <span className="shrink-0 font-mono text-[10px] text-faint">
            {row.createdAt.slice(0, 19).replace('T', ' ')}
          </span>
          <ChevronRight className="mt-0.5 h-3.5 w-3.5 shrink-0 text-faint" aria-hidden="true" />
        </button>
      ))}
    </div>
  );
}
