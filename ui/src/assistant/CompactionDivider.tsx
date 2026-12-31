import React, { useId, useState } from 'react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { AlertCircle, ChevronRight, Loader2 } from 'lucide-react';
import {
  compactionDividerLabel,
  compactionTokensSummary,
  type CompactionView,
} from './compactionFormat';

export interface CompactionDividerProps {
  compaction: CompactionView;
  /** Tests and previews may request the expanded state; timeline rows stay collapsed. */
  defaultOpen?: boolean;
}

/** Hairline row with a centered label, matching the timeline's other dividers. */
function DividerRow({
  label,
  tone = 'muted',
  leading,
}: {
  label: string;
  tone?: 'muted' | 'working' | 'failed';
  leading?: React.ReactNode;
}) {
  const labelTone =
    tone === 'failed'
      ? 'text-err'
      : tone === 'working'
        ? 'text-accent'
        : 'text-muted';
  return (
    <div className="flex min-w-0 items-center gap-2 py-0.5">
      <span className="h-px min-w-0 flex-1 bg-line/70" aria-hidden="true" />
      <span
        className={`inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap text-[12px] font-medium leading-4 ${labelTone}`}
      >
        {leading}
        {label}
      </span>
      <span className="h-px min-w-0 flex-1 bg-line/70" aria-hidden="true" />
    </div>
  );
}

/**
 * One compaction timeline row: queued/started/failed render a labeled divider,
 * and a completed compaction is a collapsed divider that toggles its markdown
 * summary on click (the OpenCode quiet-compaction behavior).
 */
export default function CompactionDivider({
  compaction,
  defaultOpen = false,
}: CompactionDividerProps) {
  const [open, setOpen] = useState(defaultOpen);
  const summaryId = useId();
  const label = compactionDividerLabel(compaction);
  const tokens = compactionTokensSummary(compaction);

  if (compaction.kind === 'queued') {
    return (
      <div
        data-compaction-divider="queued"
        data-compaction-reason={compaction.reason}
        className="min-w-0"
      >
        <DividerRow label={label} />
      </div>
    );
  }

  if (compaction.kind === 'started') {
    return (
      <div
        data-compaction-divider="started"
        data-compaction-reason={compaction.reason}
        className="min-w-0"
      >
        <DividerRow
          label={label}
          tone="working"
          leading={
            <Loader2
              className="h-3 w-3 shrink-0 animate-spin motion-reduce:animate-none"
              aria-hidden="true"
            />
          }
        />
        {tokens ? (
          <p className="pb-0.5 text-center font-mono text-[10px] tabular-nums text-faint">
            {tokens}
          </p>
        ) : null}
      </div>
    );
  }

  if (compaction.kind === 'failed') {
    return (
      <div
        data-compaction-divider="failed"
        data-compaction-reason={compaction.reason}
        role="alert"
        className="min-w-0"
      >
        <DividerRow
          label={label}
          tone="failed"
          leading={<AlertCircle className="h-3 w-3 shrink-0" aria-hidden="true" />}
        />
        {compaction.error ? (
          <p
            data-compaction-error
            className="mt-0.5 min-w-0 break-words rounded-md border border-err/30 bg-err/10 px-2 py-1 text-[11.5px] leading-4 text-ink"
          >
            {compaction.error}
          </p>
        ) : null}
      </div>
    );
  }

  const summary = compaction.summary?.trim() ?? '';
  return (
    <div
      data-compaction-divider="completed"
      data-compaction-reason={compaction.reason}
      data-compaction-open={open ? 'true' : 'false'}
      className="min-w-0"
    >
      <button
        type="button"
        data-compaction-toggle
        aria-expanded={open}
        aria-controls={open ? summaryId : undefined}
        aria-label={open ? 'Hide compaction summary' : 'Show compaction summary'}
        title={open ? 'Hide compaction summary' : 'Show compaction summary'}
        onClick={() => setOpen((value) => !value)}
        className="flex w-full min-w-0 items-center gap-2 rounded px-0.5 py-0.5 text-left transition-colors hover:bg-raised/40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40"
      >
        <span className="h-px min-w-0 flex-1 bg-line/70" aria-hidden="true" />
        <span className="inline-flex shrink-0 items-center gap-1 whitespace-nowrap text-[12px] font-medium leading-4 text-muted">
          {label}
          <ChevronRight
            className={`h-3 w-3 shrink-0 text-faint transition-transform ${open ? 'rotate-90' : ''}`}
            aria-hidden="true"
          />
        </span>
        <span className="h-px min-w-0 flex-1 bg-line/70" aria-hidden="true" />
      </button>
      {tokens ? (
        <p
          className={`pb-0.5 text-center font-mono text-[10px] tabular-nums text-faint ${
            open ? 'text-left pl-1' : ''
          }`}
        >
          {tokens}
        </p>
      ) : null}
      {open ? (
        <div
          id={summaryId}
          data-compaction-summary
          className="mt-1 min-w-0 rounded-lg border border-line/70 bg-surface/60 px-3 py-2"
        >
          {summary ? (
            <div className="assistant-markdown min-w-0 break-words text-[13px]">
              <ReactMarkdown remarkPlugins={[remarkGfm]}>{summary}</ReactMarkdown>
            </div>
          ) : (
            <p className="text-[12px] text-faint">No compaction summary was recorded.</p>
          )}
        </div>
      ) : null}
    </div>
  );
}
