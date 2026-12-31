import React from 'react';
import { ArrowUpRight, X } from 'lucide-react';
import { useAssistant } from './AssistantProvider';
import CompactionDivider from './CompactionDivider';
import { pendingQueueDisplay, queuedCompaction } from './compactionFormat';

/**
 * Pending follow-up queue above the composer. Items are server-owned inbox rows:
 * `queue` waits for the active turn to finish; `steer` redirects at the next
 * safe boundary. Removing never calls the model.
 */
export default function PendingQueue({ compact = false }: { compact?: boolean }) {
  const assistant = useAssistant();
  const { pending, scope } = assistant;
  if (!pending.length || !scope) return null;
  return (
    <section
      data-pending-queue
      aria-label="Queued messages"
      className={`mb-2 rounded-xl border border-line/80 bg-panel/80 ${
        compact ? 'px-2 py-1.5' : 'px-2.5 py-2'
      }`}
    >
      <div className="mb-1 flex items-center justify-between gap-2">
        <span className="font-mono text-[9.5px] uppercase tracking-[0.08em] text-faint">
          Follow-up queue
        </span>
        <span className="rounded border border-line bg-raised px-1 font-mono text-[9.5px] text-muted">
          {pending.length}
        </span>
      </div>
      <ul className="space-y-1">
        {pending.map((item) => {
          const steering = item.delivery === 'steer';
          const display = pendingQueueDisplay(item.text);
          return (
            <li
              key={item.id}
              data-pending-input={item.id}
              data-delivery={item.delivery}
              data-pending-compaction={display.compact ? 'true' : undefined}
              className="flex min-w-0 items-start gap-1.5 rounded-lg border border-line/70 bg-surface/80 px-2 py-1.5 text-[11.5px]"
            >
              {display.compact ? (
                <div className="min-w-0 flex-1">
                  <CompactionDivider compaction={queuedCompaction()} />
                </div>
              ) : (
                <>
                  <span
                    className={`mt-0.5 shrink-0 rounded border px-1 py-0.5 font-mono text-[9px] uppercase tracking-[0.06em] ${
                      steering
                        ? 'border-accent/40 bg-accent/10 text-accent'
                        : 'border-line bg-raised text-muted'
                    }`}
                  >
                    {steering ? 'Steering' : 'Queued'}
                  </span>
                  <span
                    className="min-w-0 flex-1 whitespace-pre-wrap break-words leading-[1.45] text-ink"
                    title={item.text}
                  >
                    {item.text}
                  </span>
                </>
              )}
              <span className="flex shrink-0 items-center gap-0.5">
                {!steering ? (
                  <button
                    type="button"
                    aria-label={`Steer queued message: ${item.text}`}
                    title="Steer the assistant now (stops the active turn at its next boundary)"
                    onClick={() => void assistant.steerPending(item.id)}
                    className="inline-flex h-6 items-center gap-1 rounded-md border border-accent/35 bg-accent/10 px-1.5 text-[10px] font-medium text-accent hover:bg-accent/20 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                  >
                    <ArrowUpRight className="h-3 w-3" aria-hidden="true" />
                    Steer
                  </button>
                ) : null}
                <button
                  type="button"
                  aria-label={`Remove queued message: ${item.text}`}
                  title="Remove this pending message"
                  onClick={() => void assistant.removePending(item.id)}
                  className="grid h-6 w-6 place-items-center rounded-md text-faint hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                >
                  <X className="h-3 w-3" aria-hidden="true" />
                </button>
              </span>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
