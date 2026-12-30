import React from 'react';
import { X } from 'lucide-react';
import type { ContextRef } from '../types/index';
import { contextKindLabel, contextRefKey } from './contextRefs';
import { quotedRangeLabel, type QuotedFileRange } from './quotedRanges';

/** Shared explicit context and quoted file-range chips for both composers. */
export default function ComposerContextChips({
  refs,
  refLabel,
  onRemoveRef,
  quotedRanges,
  onRemoveQuote,
}: {
  refs: ContextRef[];
  refLabel: (ref: ContextRef) => string;
  onRemoveRef: (ref: ContextRef) => void;
  quotedRanges: QuotedFileRange[];
  onRemoveQuote: (id: string) => void;
}) {
  return (
    <>
      {refs.map((ref) => {
        const key = contextRefKey(ref);
        return (
          <span
            key={key}
            className="inline-flex max-w-full items-center gap-1 rounded-md border border-accent/30 bg-accent/10 px-1.5 py-0.5 text-[10px] text-accent"
          >
            <span className="inline-flex max-w-[220px] min-w-0 items-center gap-1 truncate">
              <span className="shrink-0 text-accent/65">{contextKindLabel(ref.kind)}</span>
              <span className="truncate">{refLabel(ref)}</span>
            </span>
            <button
              type="button"
              aria-label={`Remove context ${refLabel(ref)}`}
              title={`Remove ${refLabel(ref)}`}
              onClick={() => onRemoveRef(ref)}
              className="rounded p-0.5 text-accent/70 hover:text-accent focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50"
            >
              <X className="h-2.5 w-2.5" aria-hidden="true" />
            </button>
          </span>
        );
      })}
      {quotedRanges.map((range) => (
        <span
          key={range.id}
          data-quoted-range-chip={range.id}
          title={range.comment ? `${range.comment}\n\n${range.text}` : range.text}
          className="inline-flex max-w-full items-center gap-1 rounded-md border border-warn/35 bg-warn/10 px-1.5 py-0.5 text-[10px] text-ink"
        >
          <span className="shrink-0 font-medium uppercase tracking-[0.04em] text-warn">
            Quote
          </span>
          <span className="max-w-[190px] truncate font-mono">{quotedRangeLabel(range)}</span>
          {range.comment ? (
            <span
              data-quoted-range-comment
              className="max-w-[140px] truncate text-[10px] italic text-muted"
              title={range.comment}
            >
              {range.comment}
            </span>
          ) : null}
          <button
            type="button"
            aria-label={`Remove quoted range ${quotedRangeLabel(range)}`}
            title={`Remove quoted range ${quotedRangeLabel(range)}`}
            onClick={() => onRemoveQuote(range.id)}
            className="rounded p-0.5 text-warn/80 hover:text-ink focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50"
          >
            <X className="h-2.5 w-2.5" aria-hidden="true" />
          </button>
        </span>
      ))}
    </>
  );
}
