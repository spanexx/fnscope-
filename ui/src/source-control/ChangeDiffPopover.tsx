import React, { useEffect, useState } from 'react';
import { ArrowUpRight, X } from 'lucide-react';
import { changeBadgeLabel, changeBadgeTone, changeSourceLabel } from './changeFeed';
import type { ChangeMark } from './changeFeed';
import DiffViewer from './DiffViewer';
import { diffStats } from './diffModel';

/** Badge/panel tone classes shared by the node badge, the story strip and this panel. */
export const CHANGE_TONE_CLASS: Record<'ok' | 'accent' | 'warn' | 'neutral', string> = {
  ok: 'border-ok/40 bg-ok/10 text-ok',
  accent: 'border-accent/40 bg-accent/10 text-accent',
  warn: 'border-warn/40 bg-warn/10 text-warn',
  neutral: 'border-line bg-surface/70 text-muted',
};

interface ChangeDiffPopoverProps {
  /** The stored change mark whose bounded diff is shown. */
  mark: ChangeMark;
  /** Mark this function's change reviewed. */
  onReview: () => void;
  /** Drop every unreviewed change mark. */
  onClearAll: () => void;
  /** Collapse the panel; called on outside pointerdown and Escape too. */
  onClose: () => void;
  /** Open the unified drawer focused on this file's change. */
  onOpenSourceControl?: () => void;
}

/** Scrollable diff panel anchored under a change badge; closes on outside click or Escape. */
export default function ChangeDiffPopover({
  mark,
  onReview,
  onClearAll,
  onClose,
  onOpenSourceControl,
}: ChangeDiffPopoverProps) {
  const [view, setView] = useState<'unified' | 'split'>('unified');

  useEffect(() => {
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as HTMLElement | null;
      if (target?.closest('[data-change-popover]')) return;
      onClose();
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') onClose();
    };
    window.addEventListener('pointerdown', onPointerDown);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.removeEventListener('pointerdown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [onClose]);

  const stats = diffStats(mark.diffText);

  return (
    <div
      data-change-popover
      role="dialog"
      aria-label={`Change details for ${mark.kind} function`}
      onPointerDown={(event) => event.stopPropagation()}
      className="flex max-h-[min(82vh,580px)] w-[min(640px,calc(100vw-2rem))] flex-col overflow-hidden rounded-xl border border-line-strong bg-surface p-3 text-left shadow-2xl"
    >
      <header className="flex flex-wrap items-center gap-2">
        <span
          className={`inline-flex items-center border px-1.5 py-0.5 font-mono text-[10px] uppercase tracking-[0.08em] ${
            CHANGE_TONE_CLASS[changeBadgeTone(mark)]
          }`}
        >
          {changeBadgeLabel(mark)}
        </span>
        <span className="font-mono text-[10px] text-faint">
          {changeSourceLabel(mark.source)} · {mark.kind}
        </span>
        <span className="font-mono text-[10px] text-ok">+{mark.addedLines}</span>
        <span className="font-mono text-[10px] text-err">-{mark.removedLines}</span>
        <span className="font-mono text-[10px] text-faint">r{mark.revision}</span>
        <span className="ml-auto inline-flex overflow-hidden rounded border border-line bg-bg text-[10px]">
          {(['split', 'unified'] as const).map((mode) => (
            <button
              key={mode}
              type="button"
              data-diff-mode={mode}
              aria-pressed={view === mode}
              onClick={() => setView(mode)}
              className={`px-2 py-1 capitalize transition-colors ${
                view === mode ? 'bg-raised text-ink' : 'text-muted hover:text-ink'
              }`}
            >
              {mode === 'split' ? 'Split' : 'Unified'}
            </button>
          ))}
        </span>
        <button
          type="button"
          onClick={onClose}
          aria-label="Close change details"
          className="rounded p-0.5 text-faint transition-colors hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
        >
          <X className="h-3.5 w-3.5" aria-hidden="true" />
        </button>
      </header>

      <div className="min-h-0 flex-1 overflow-hidden">
        <DiffViewer
          diffText={mark.diffText}
          view={view}
          maxHeightClass="max-h-[min(46vh,320px)]"
          testId="change-popover-diff"
        />
      </div>

      <footer className="mt-2 flex flex-wrap items-center gap-2">
        <button
          type="button"
          onClick={() => {
            onReview();
            onClose();
          }}
          className="rounded border border-accent/40 bg-accent/10 px-2 py-1 text-[11.5px] font-medium text-accent transition-colors hover:bg-accent/15 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
        >
          Mark reviewed
        </button>
        <button
          type="button"
          onClick={() => {
            onClearAll();
            onClose();
          }}
          className="rounded border border-line px-2 py-1 text-[11.5px] text-muted transition-colors hover:border-line-strong hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
        >
          Clear all
        </button>
        {onOpenSourceControl ? (
          <button
            type="button"
            data-open-source-control
            onClick={() => {
              onOpenSourceControl();
              onClose();
            }}
            className="inline-flex items-center gap-1 rounded px-1.5 py-1 text-[11.5px] font-medium text-accent transition-colors hover:bg-accent/10 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            Open in Source Control
            <ArrowUpRight className="h-3 w-3" aria-hidden="true" />
          </button>
        ) : null}
        <span className="ml-auto font-mono text-[10px] text-faint">
          Scrollable · 1 of {stats.hunks} hunk{stats.hunks === 1 ? '' : 's'}
        </span>
      </footer>
    </div>
  );
}
