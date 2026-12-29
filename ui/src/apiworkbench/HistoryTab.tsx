import React from 'react';
import { Clock3, Eraser } from 'lucide-react';
import type { HistoryEntry } from './types';
import { EmptyHint, IconAction, formatMs } from './ui';
import { ResizeHandle, useResizableColumns } from './resizable';

interface Props {
  tabs?: React.ReactNode;
  entries: HistoryEntry[];
  onClear: () => void;
}

/** Session history of sends, scenario runs and load simulations on the shared rail layout. */
export default function HistoryTab({ tabs, entries, onClear }: Props) {
  const cols = useResizableColumns({ leftDefault: 260, leftMax: 420 });
  return (
    <div className="grid min-h-0 flex-1" style={{ gridTemplateColumns: `${cols.left}px minmax(0,1fr)` }} data-history-tab>
      <aside className="api-rail relative flex min-h-0 flex-col gap-3 overflow-y-auto p-3">
        {tabs}
        <div className="flex items-center justify-between px-1 pt-1">
          <p className="api-label">History</p>
          <IconAction label="Clear history" size="sm" variant="ghost" onClick={onClear} disabled={entries.length === 0}>
            <Eraser className="h-3.5 w-3.5" aria-hidden="true" />
          </IconAction>
        </div>
        <p className="px-1 text-[11.5px] leading-5 text-muted">
          Sends, scenario runs and load simulations from this session, newest first.
        </p>
        <div className="api-divider mt-1 pt-3">
          <p className="flex items-center gap-1.5 px-1 font-mono text-[10.5px] text-faint">
            <Clock3 className="h-3 w-3" aria-hidden="true" />
            {entries.length} recorded {entries.length === 1 ? 'entry' : 'entries'}
          </p>
        </div>
        <ResizeHandle side="left" active={cols.dragging === 'left'} onPointerDown={cols.startLeft} onDoubleClick={cols.resetLeft} />
      </aside>
      <section className="api-pane flex min-h-0 flex-col overflow-y-auto p-5">
        {entries.length === 0 ? (
          <EmptyHint>Nothing sent yet. Requests, scenario runs and load simulations are listed here.</EmptyHint>
        ) : (
          <div className="api-card overflow-hidden">
            <table className="w-full border-collapse text-[12px]">
              <thead>
                <tr className="border-b border-line text-left font-mono text-[10px] uppercase tracking-[0.08em] text-faint">
                  <th className="px-4 py-2.5">Kind</th>
                  <th className="px-4 py-2.5">Label</th>
                  <th className="px-4 py-2.5">Result</th>
                  <th className="px-4 py-2.5">Duration</th>
                  <th className="px-4 py-2.5">Time</th>
                </tr>
              </thead>
              <tbody>
                {entries.map((entry) => (
                  <tr key={entry.id} className="api-enter border-b border-line/60 last:border-b-0">
                    <td className="px-4 py-2.5 font-mono text-[10.5px] uppercase text-muted">{entry.kind}</td>
                    <td className="px-4 py-2.5 font-mono text-ink">{entry.label}</td>
                    <td className={`px-4 py-2.5 font-mono ${entry.ok ? 'text-ok' : 'text-err'}`}>{entry.status}</td>
                    <td className="px-4 py-2.5 font-mono text-muted">{formatMs(entry.durationMs)}</td>
                    <td className="px-4 py-2.5 font-mono text-faint">{entry.at}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>
    </div>
  );
}
