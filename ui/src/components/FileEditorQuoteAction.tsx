import React, { useEffect, useState } from 'react';
import { Quote } from 'lucide-react';
import type { QuotedFileRange } from '../assistant/quotedRanges';

/** Compact floating action shown while the editor holds a non-empty selection. */
export default function FileEditorQuoteAction({
  quote,
  onQuote,
}: {
  quote: QuotedFileRange;
  onQuote: (comment?: string) => void;
}) {
  const [comment, setComment] = useState('');
  useEffect(() => {
    setComment('');
  }, [quote.id]);
  const lines =
    quote.startLine === quote.endLine
      ? `line ${quote.startLine}`
      : `lines ${quote.startLine}\u2013${quote.endLine}`;
  const submit = () => onQuote(comment.trim() || undefined);
  return (
    <div
      data-quote-to-assistant-action
      className="pointer-events-auto absolute right-2 top-2 z-20 flex max-w-[calc(100%-1rem)] flex-wrap items-center gap-1 rounded-lg border border-warn/45 bg-surface/95 px-1 py-0.5 shadow-[0_8px_24px_rgb(var(--shadow)/0.22)] backdrop-blur"
    >
      <span className="px-1 font-mono text-[10px] text-muted">{lines}</span>
      <input
        type="text"
        data-quote-comment
        value={comment}
        onChange={(event) => setComment(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === 'Enter') {
            event.preventDefault();
            event.stopPropagation();
            submit();
          } else if (event.key === 'Escape') {
            event.stopPropagation();
            setComment('');
          }
        }}
        placeholder="Add comment…"
        aria-label="Add comment to quote"
        maxLength={500}
        spellCheck={false}
        className="h-6 w-[250px] min-w-0 rounded-md border border-line bg-panel px-1.5 text-[10.5px] text-ink placeholder:text-faint focus:border-accent/60 focus:outline-none focus:ring-1 focus:ring-accent/20"
      />
      <button
        type="button"
        data-quote-to-assistant
        onClick={submit}
        title="Quote the selected lines to the Assistant and Live Operator (Ctrl/Cmd+Shift+L)"
        className="inline-flex items-center gap-1 rounded-md border border-warn/45 bg-warn/15 px-1.5 py-0.5 text-[10.5px] font-medium text-ink transition-colors hover:bg-warn/25 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
      >
        <Quote className="h-3 w-3 text-warn" aria-hidden="true" />
        Quote to Assistant
      </button>
    </div>
  );
}
