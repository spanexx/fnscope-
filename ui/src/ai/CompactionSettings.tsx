import React from 'react';
import { Loader2 } from 'lucide-react';
import Button from '../components/Button';
import {
  COMPACTION_BUFFERS,
  contextWindowLabel,
} from '../assistant/compactionFormat';
import { AI_HELPER, AI_INPUT, Segmented, Switch } from './settingsUi';

const ROW_CLASS =
  'grid gap-x-5 gap-y-2 py-3.5 sm:grid-cols-[168px_minmax(0,1fr)] sm:items-start';
const ROW_LABEL = 'pt-0.5 text-[13px] font-medium text-ink';

export interface CompactionSettingsProps {
  contextWindow: number | null;
  autoCompaction: boolean;
  onAutoCompactionChange(next: boolean): void;
  compactionKeepTokens: number;
  onCompactionKeepTokensChange(next: number): void;
  compactionBuffer: string;
  onCompactionBufferChange(next: string): void;
  busy: boolean;
  compacting: boolean;
  onCompactNow(): void;
}

/**
 * Memory-tab conversation compaction controls: detected context window, automatic
 * compaction switch, kept-token tail, buffer percentage and the manual trigger.
 */
export default function CompactionSettings({
  contextWindow,
  autoCompaction,
  onAutoCompactionChange,
  compactionKeepTokens,
  onCompactionKeepTokensChange,
  compactionBuffer,
  onCompactionBufferChange,
  busy,
  compacting,
  onCompactNow,
}: CompactionSettingsProps) {
  const bufferOptions = (
    (COMPACTION_BUFFERS as readonly string[]).includes(compactionBuffer)
      ? [...COMPACTION_BUFFERS]
      : [compactionBuffer, ...COMPACTION_BUFFERS]
  ).map((value) => ({ value, label: value }));
  return (
    <>
      <div className={ROW_CLASS} data-compaction-context-window>
        <p className={ROW_LABEL}>Context window</p>
        <div className="min-w-0">
          <p data-context-window className="font-mono text-[12.5px] text-ink">
            {contextWindowLabel(contextWindow)}
          </p>
          <p className={`${AI_HELPER} mt-1`}>
            Auto-detected from the active model; 200,000 tokens are used as the fallback
            when the model does not report a window.
          </p>
        </div>
      </div>

      <div className={ROW_CLASS} data-compaction-auto>
        <p className={ROW_LABEL}>Auto-compaction</p>
        <div className="flex min-w-0 items-center justify-between gap-4">
          <p className={AI_HELPER}>
            Automatically summarize the conversation before it fills the context window.
          </p>
          <Switch
            checked={autoCompaction}
            disabled={busy}
            onChange={onAutoCompactionChange}
            label="Auto-compact conversation"
          />
        </div>
      </div>

      <div className={ROW_CLASS} data-compaction-keep>
        <p className={ROW_LABEL}>Tokens kept after compaction</p>
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <input
              type="number"
              min={0}
              step={1000}
              aria-label="Recent tokens kept after compaction"
              value={compactionKeepTokens}
              disabled={busy}
              onChange={(event) =>
                onCompactionKeepTokensChange(
                  event.target.value === '' ? 0 : Number(event.target.value)
                )
              }
              className={`${AI_INPUT} w-[140px]`}
            />
            <span className="font-mono text-[11.5px] text-faint">tokens</span>
          </div>
          <p className={`${AI_HELPER} mt-1`}>
            Recent messages in this tail stay verbatim after compaction; everything older
            is replaced by the summary. Default: 15,000.
          </p>
        </div>
      </div>

      <div className={ROW_CLASS} data-compaction-buffer>
        <p className={ROW_LABEL}>Compaction buffer</p>
        <div className="min-w-0">
          <Segmented
            ariaLabel="Compaction buffer"
            value={compactionBuffer}
            disabled={busy}
            onChange={onCompactionBufferChange}
            options={bufferOptions}
          />
          <p className={`${AI_HELPER} mt-1.5`}>
            Free context reserved before compaction starts. Default: 15%.
          </p>
        </div>
      </div>

      <div className={ROW_CLASS} data-compaction-now>
        <p className={ROW_LABEL}>Compact now</p>
        <div className="flex min-w-0 flex-wrap items-center justify-between gap-3">
          <p className={AI_HELPER}>
            Summarize the conversation immediately. While a turn is active, this queues
            as a pending /compact request.
          </p>
          <Button
            type="button"
            variant="secondary"
            size="sm"
            disabled={busy || compacting}
            onClick={onCompactNow}
            data-compact-now
          >
            {compacting ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
            ) : null}
            Compact now
          </Button>
        </div>
      </div>
    </>
  );
}
