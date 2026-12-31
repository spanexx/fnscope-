import React from 'react';
import { AlertCircle, CheckCircle2, HelpCircle } from 'lucide-react';
import Button from '../components/Button';
import {
  COMPACTION_MODES,
  PROMPT_BUDGET_LABEL,
  TOKEN_CEILINGS,
} from '../assistant/session';
import type { AssistantCompactionMode, AssistantTokenCeiling } from '../types/index';
import CompactionSettings from './CompactionSettings';
import { AI_HELPER, Segmented, Switch } from './settingsUi';

const MODE_LABEL: Record<AssistantCompactionMode, string> = {
  deterministic: 'Deterministic',
  llm: 'LLM',
};

const CEILING_LABEL: Record<AssistantTokenCeiling, string> = {
  16000: '16K',
  50000: '50K',
  200000: '200K',
};

const ROW_CLASS =
  'grid gap-x-5 gap-y-2 py-3.5 sm:grid-cols-[168px_minmax(0,1fr)] sm:items-start';
const ROW_LABEL = 'pt-0.5 text-[13px] font-medium text-ink';

export interface MemoryTabProps {
  error: string | null;
  notice: string | null;
  enrichScans: boolean;
  onEnrichScansChange(next: boolean): void;
  tokenCeiling: AssistantTokenCeiling;
  onTokenCeilingChange(next: AssistantTokenCeiling): void;
  compactionMode: AssistantCompactionMode;
  onCompactionModeChange(next: AssistantCompactionMode): void;
  autoCompaction: boolean;
  onAutoCompactionChange(next: boolean): void;
  compactionBuffer: string;
  onCompactionBufferChange(next: string): void;
  compactionKeepTokens: number;
  onCompactionKeepTokensChange(next: number): void;
  contextWindow: number | null;
  compacting: boolean;
  onCompactNow(): void;
  selectedManagesOwnContext: boolean;
  selectedEngineName: string;
  busy: boolean;
  onReset(): void;
}

/** Memory settings tab: enrichment, prompt budget, culture notes and conversation compaction. */
export default function MemoryTab({
  error,
  notice,
  enrichScans,
  onEnrichScansChange,
  tokenCeiling,
  onTokenCeilingChange,
  compactionMode,
  onCompactionModeChange,
  autoCompaction,
  onAutoCompactionChange,
  compactionBuffer,
  onCompactionBufferChange,
  compactionKeepTokens,
  onCompactionKeepTokensChange,
  contextWindow,
  compacting,
  onCompactNow,
  selectedManagesOwnContext,
  selectedEngineName,
  busy,
  onReset,
}: MemoryTabProps) {
  return (
    <div className="space-y-3">
      {error ? (
        <div
          role="alert"
          className="flex items-start gap-2 rounded-md border border-err/35 bg-err/10 px-3 py-2 text-[12px] leading-5 text-ink"
        >
          <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-err" aria-hidden="true" />
          <span className="whitespace-pre-wrap">{error}</span>
        </div>
      ) : null}
      {notice ? (
        <div className="flex items-start gap-2 rounded-md border border-ok/35 bg-ok/10 px-3 py-2 text-[12px] leading-5 text-ink">
          <CheckCircle2 className="mt-0.5 h-3.5 w-3.5 shrink-0 text-ok" aria-hidden="true" />
          <span>{notice}</span>
        </div>
      ) : null}

      <div className="divide-y divide-line/70 border-y border-line/70">
        <div className={ROW_CLASS}>
          <p className={ROW_LABEL}>Automatic scan enrichment</p>
          <div className="flex min-w-0 items-center justify-between gap-4">
            <p className={AI_HELPER}>
              Generate function descriptions and step explanations automatically when running
              scans without <code className="font-mono text-[11px]">--enrich</code>.
            </p>
            <Switch
              checked={enrichScans}
              disabled={busy}
              onChange={onEnrichScansChange}
              label="Use AI for scan enrichment"
            />
          </div>
        </div>

        <div className={ROW_CLASS}>
          <p className={ROW_LABEL}>{PROMPT_BUDGET_LABEL}</p>
          <div className="min-w-0">
            {selectedManagesOwnContext ? (
              <p className={AI_HELPER}>
                Context window is managed by {selectedEngineName}. fnscope&apos;s prompt budget
                applies only when the Built-in engine is active.
              </p>
            ) : (
              <>
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <p className={`${AI_HELPER} flex items-center gap-1.5`}>
                    Caps working context tokens while preserving full history in SQLite.
                    <span
                      className="inline-flex text-faint"
                      title="Every message stays archived in SQLite; this caps the Built-in engine's working prompt budget."
                      aria-label="About the fnscope prompt budget"
                    >
                      <HelpCircle className="h-3.5 w-3.5" aria-hidden="true" />
                    </span>
                  </p>
                  <Segmented
                    ariaLabel="fnscope prompt budget"
                    value={String(tokenCeiling)}
                    disabled={busy}
                    onChange={(value) => onTokenCeilingChange(Number(value) as AssistantTokenCeiling)}
                    options={TOKEN_CEILINGS.map((ceiling) => ({
                      value: String(ceiling),
                      label: CEILING_LABEL[ceiling],
                    }))}
                  />
                </div>
              </>
            )}
          </div>
        </div>

        <div className={ROW_CLASS}>
          <p className={ROW_LABEL}>Culture note compaction</p>
          <div className="flex min-w-0 flex-wrap items-center justify-between gap-3">
            <p className={AI_HELPER}>
              Choose how project memory condenses when notes outgrow their token budget.
            </p>
            <Segmented
              ariaLabel="Culture note compaction"
              value={compactionMode}
              disabled={busy}
              onChange={(value) => onCompactionModeChange(value as AssistantCompactionMode)}
              options={COMPACTION_MODES.map((mode) => ({
                value: mode,
                label: MODE_LABEL[mode],
              }))}
            />
          </div>
        </div>

        <CompactionSettings
          contextWindow={contextWindow}
          autoCompaction={autoCompaction}
          onAutoCompactionChange={onAutoCompactionChange}
          compactionKeepTokens={compactionKeepTokens}
          onCompactionKeepTokensChange={onCompactionKeepTokensChange}
          compactionBuffer={compactionBuffer}
          onCompactionBufferChange={onCompactionBufferChange}
          busy={busy}
          compacting={compacting}
          onCompactNow={onCompactNow}
        />

        <div className={ROW_CLASS}>
          <p className={ROW_LABEL}>Reset saved settings</p>
          <div className="flex min-w-0 flex-wrap items-center justify-between gap-3">
            <p className={AI_HELPER}>
              Remove saved browser settings and provider profiles; environment variables and
              defaults apply again.
            </p>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={onReset}
              disabled={busy}
              title="Remove the saved browser settings"
            >
              Reset
            </Button>
          </div>
        </div>
      </div>
    </div>
  );
}
