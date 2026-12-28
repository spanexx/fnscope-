import React, { useEffect } from 'react';
import { X } from 'lucide-react';
import { changeBadgeLabel, changeBadgeTone, changeSourceLabel } from '../blueprints/changeFeed';
import type { ChangeMark } from '../blueprints/changeFeed';

/** Badge/panel tone classes shared by the node badge, the story strip and this panel. */
export const CHANGE_TONE_CLASS: Record<'ok' | 'accent' | 'warn' | 'neutral', string> = {
  ok: 'border-ok/40 bg-ok/10 text-ok',
  accent: 'border-accent/40 bg-accent/10 text-accent',
  warn: 'border-warn/40 bg-warn/10 text-warn',
  neutral: 'border-line bg-surface/70 text-muted',
};

/** One unified-diff line stays readable without a syntax highlighter. */
function diffLineClass(line: string): string {
  if (line.startsWith('@@')) return 'bg-accent/5 text-accent';
  if (line.startsWith('+++') || line.startsWith('---')) return 'text-muted';
  if (line.startsWith('+')) return 'bg-ok/10 text-ok';
  if (line.startsWith('-')) return 'bg-err/10 text-err';
  return 'text-muted';
}

interface ChangeDiffPopoverProps {
  /** The stored change mark whose bounded diff is shown. */
  mark: ChangeMark;
  /** Mark this function's change reviewed. */
  onReview: () => void;
  /** Drop every unreviewed change mark. */
  onClearAll: () => void;
  /** Collapse the panel; called on outside pointerdown and Escape too. */
  onClose: () => void;
}

/** Compact diff panel anchored under a change badge; closes on outside click or Escape. */
export default function ChangeDiffPopover({
  mark,
  onReview,
  onClearAll,
  onClose,
}: ChangeDiffPopoverProps) {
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

  const lines = mark.diffText ? mark.diffText.split('\n') : [];

  return (
    <div
      data-change-popover
      role="dialog"
      aria-label={`Change details for ${mark.kind} function`}
      onPointerDown={(event) => event.stopPropagation()}
      className="max-h-[320px] w-[min(420px,calc(100vw-2rem))] overflow-auto rounded-xl border border-line-strong bg-surface p-2.5 text-left shadow-2xl"
    >
      <header className="flex flex-wrap items-center gap-1.5">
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
        <button
          type="button"
          onClick={onClose}
          aria-label="Close change details"
          className="ml-auto rounded p-0.5 text-faint transition-colors hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
        >
          <X className="h-3 w-3" aria-hidden="true" />
        </button>
      </header>
      {lines.length ? (
        <pre className="mt-2 max-h-48 overflow-auto rounded-lg border border-line bg-bg/60 p-2 font-mono text-[10.5px] leading-4">
          {lines.map((line, index) => (
            <span key={index} className={`block ${diffLineClass(line)}`}>
              {line || ' '}
            </span>
          ))}
        </pre>
      ) : (
        <p className="mt-2 font-mono text-[11px] text-faint">No diff stored for this change.</p>
      )}
      <footer className="mt-2 flex items-center gap-2">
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
      </footer>
    </div>
  );
}
