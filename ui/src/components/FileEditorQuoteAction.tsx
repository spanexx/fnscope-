import React from 'react';
import { Quote } from 'lucide-react';
import type { QuotedFileRange } from '../assistant/quotedRanges';

/** Compact floating action shown while the editor holds a non-empty selection. */
export default function FileEditorQuoteAction({
  quote,
  onQuote,
}: {
  quote: QuotedFileRange;
  onQuote: () => void;
}) {
  const lines =
    quote.startLine === quote.endLine
      ? `line ${quote.startLine}`
      : `lines ${quote.startLine}\u2013${quote.endLine}`;
  return (
    <div
      data-quote-to-assistant-action
      className="pointer-events-auto absolute right-2 top-2 z-20 flex items-center gap-1 rounded-lg border border-warn/45 bg-surface/95 px-1 py-0.5 shadow-[0_8px_24px_rgb(var(--shadow)/0.22)] backdrop-blur"
    >
      <span className="px-1 font-mono text-[10px] text-muted">{lines}</span>
      <button
        type="button"
        data-quote-to-assistant
        onClick={onQuote}
        title="Quote the selected lines to the Assistant and Live Operator (Ctrl/Cmd+Shift+L)"
        className="inline-flex items-center gap-1 rounded-md border border-warn/45 bg-warn/15 px-1.5 py-0.5 text-[10.5px] font-medium text-ink transition-colors hover:bg-warn/25 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
      >
        <Quote className="h-3 w-3 text-warn" aria-hidden="true" />
        Quote to Assistant
      </button>
    </div>
  );
}
