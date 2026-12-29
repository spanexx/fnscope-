import React from 'react';
import { Clock3, Eraser } from 'lucide-react';
import type { HistoryEntry } from './types';
import { buttonClass, EmptyHint, formatMs } from './ui';

interface Props {
  entries: HistoryEntry[];
  onClear: () => void;
}

/** Session history of sends, scenario runs and load simulations. */
export default function HistoryTab({ entries, onClear }: Props) {
  return (
    <div className="flex min-h-0 flex-1 flex-col bg-surface p-4" data-history-tab>
      <div className="mb-3 flex items-center justify-between">
        <div className="flex items-center gap-2">
          <Clock3 className="h-4 w-4 text-accent" aria-hidden="true" />
          <h2 className="text-[13px] font-semibold text-ink">Session history</h2>
          <span className="text-[11px] text-faint">sends, scenario runs and load simulations in this tab</span>
        </div>
        <button type="button" className={buttonClass} onClick={onClear} disabled={entries.length === 0}>
          <Eraser className="h-3.5 w-3.5" aria-hidden="true" /> Clear
        </button>
      </div>
      {entries.length === 0 ? (
        <EmptyHint>Nothing sent yet. Requests, scenario runs and load simulations are listed here.</EmptyHint>
      ) : (
        <table className="w-full border-collapse text-[12px]">
          <thead>
            <tr className="border-b border-line text-left font-mono text-[10px] uppercase tracking-[0.06em] text-faint">
              <th className="py-2 pr-3">Kind</th>
              <th className="py-2 pr-3">Label</th>
              <th className="py-2 pr-3">Result</th>
              <th className="py-2 pr-3">Duration</th>
              <th className="py-2">Time</th>
            </tr>
          </thead>
          <tbody>
            {entries.map((entry) => (
              <tr key={entry.id} className="border-b border-line/50">
                <td className="py-2 pr-3 font-mono text-[10.5px] uppercase text-muted">{entry.kind}</td>
                <td className="py-2 pr-3 font-mono text-ink">{entry.label}</td>
                <td className={`py-2 pr-3 font-mono ${entry.ok ? 'text-ok' : 'text-err'}`}>{entry.status}</td>
                <td className="py-2 pr-3 font-mono text-muted">{formatMs(entry.durationMs)}</td>
                <td className="py-2 font-mono text-faint">{entry.at}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}
