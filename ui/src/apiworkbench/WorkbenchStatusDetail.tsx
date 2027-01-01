import React from 'react';
import { formatMs } from './ui';
import type { HistoryEntry } from './types';

interface WorkbenchStatusDetailProps {
  entry?: HistoryEntry | null;
  verdict: { ok: boolean; text: string } | null;
}

/** Compact API request/verdict summary shown in the shared detached status bar. */
export default function WorkbenchStatusDetail({ entry, verdict }: WorkbenchStatusDetailProps) {
  return (
    <>
      <span className="truncate">
        {entry
          ? `${entry.kind} ${entry.label} ${entry.status} · ${formatMs(entry.durationMs)}`
          : 'no requests yet'}
      </span>
      {verdict ? (
        <span
          className={`api-pop inline-flex shrink-0 items-center gap-1.5 rounded-full border px-2 py-0.5 text-[10px] font-semibold ${
            verdict.ok
              ? 'border-ok/40 bg-ok/10 text-ok'
              : 'border-err/40 bg-err/10 text-err'
          }`}
        >
          {verdict.text}
        </span>
      ) : null}
    </>
  );
}
