/**
 * Pure parsing and formatting for conversation compaction: agent-event payloads,
 * `/compact` command detection, delivery choice and the additive settings fields.
 * Kept DOM-free so timeline dividers, the pending queue and unit tests agree.
 */
import { formatCount } from '../lib/format';
import type { AssistantMessage, AssistantRequest } from '../types/index';

/** Visual lifecycle of one compaction row. */
export type CompactionKind = 'queued' | 'started' | 'completed' | 'failed';

/** Agent event kinds emitted by the server for conversation compaction. */
export const COMPACTION_EVENT_KINDS = [
  'CompactionQueued',
  'CompactionStarted',
  'CompactionCompleted',
  'CompactionFailed',
] as const;

/** Normalized compaction payload rendered by the timeline divider. */
export interface CompactionView {
  kind: CompactionKind;
  reason: string;
  model?: string;
  tokensBefore?: number;
  tokensAfter?: number;
  ceiling?: number;
  throughSeq?: number;
  summary?: string;
  error?: string;
}

/** Defaults for the additive auto-compaction settings. */
export const DEFAULT_AUTO_COMPACTION = true;
export const DEFAULT_COMPACTION_BUFFER = '15%';
export const DEFAULT_COMPACTION_KEEP_TOKENS = 15000;
export const COMPACTION_BUFFERS = ['10%', '15%', '20%'] as const;
export const CONTEXT_WINDOW_FALLBACK = 200000;

const EVENT_KIND_TO_COMPACTION: Record<string, CompactionKind> = {
  CompactionQueued: 'queued',
  CompactionStarted: 'started',
  CompactionCompleted: 'completed',
  CompactionFailed: 'failed',
};

function record(value: unknown): Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
}

function text(value: unknown): string {
  return typeof value === 'string' ? value : '';
}

function optionalNumber(value: unknown): number | undefined {
  const parsed =
    typeof value === 'number'
      ? value
      : typeof value === 'string' && value.trim()
        ? Number(value)
        : Number.NaN;
  return Number.isFinite(parsed) && parsed >= 0 ? Math.trunc(parsed) : undefined;
}

function optionalString(value: unknown): string | undefined {
  const trimmed = text(value).trim();
  return trimmed ? trimmed : undefined;
}

/** Normalizes compacted summary markdown: LF endings and no triple blank lines. */
export function formatCompactionSummary(value: unknown): string {
  return text(value)
    .replace(/\r\n?/g, '\n')
    .replace(/[ \t]+\n/g, '\n')
    .replace(/\n{3,}/g, '\n\n')
    .trim();
}

/** True when an agent event kind belongs to conversation compaction. */
export function isCompactionEventKind(kind: unknown): boolean {
  return typeof kind === 'string' && kind in EVENT_KIND_TO_COMPACTION;
}

/**
 * Parses one compaction event defensively. Older backends may omit optional
 * fields (model, token counts, throughSeq), and unknown kinds return null.
 */
export function parseCompactionEvent(kind: unknown, payload: unknown): CompactionView | null {
  const family = typeof kind === 'string' ? EVENT_KIND_TO_COMPACTION[kind] : undefined;
  if (!family) return null;
  const raw = record(payload);
  const reason = optionalString(raw.reason) ?? 'manual';
  const model = optionalString(raw.model);
  const tokensBefore = optionalNumber(raw.tokensBefore);
  const tokensAfter = optionalNumber(raw.tokensAfter);
  const ceiling = optionalNumber(raw.ceiling);
  const throughSeq = optionalNumber(raw.throughSeq);
  const view: CompactionView = {
    kind: family,
    reason,
    ...(model ? { model } : {}),
    ...(tokensBefore !== undefined ? { tokensBefore } : {}),
    ...(tokensAfter !== undefined ? { tokensAfter } : {}),
    ...(ceiling !== undefined ? { ceiling } : {}),
    ...(throughSeq !== undefined ? { throughSeq } : {}),
  };
  if (family === 'completed') {
    view.summary = formatCompactionSummary(raw.summary);
  }
  if (family === 'failed') {
    view.error = optionalString(raw.error) ?? 'Compaction failed';
  }
  return view;
}

/** Timeline divider label for one compaction row. */
export function compactionDividerLabel(view: CompactionView): string {
  switch (view.kind) {
    case 'queued':
      return 'Session compaction queued';
    case 'started':
      return 'Compacting\u2026';
    case 'completed':
      return 'Compacted';
    case 'failed':
      return 'Compaction failed';
  }
}

/** Step state the timeline row maps to, shared with `agentEvents.ts`. */
export function compactionStepState(view: CompactionView): 'queued' | 'working' | 'done' | 'failed' {
  switch (view.kind) {
    case 'queued':
      return 'queued';
    case 'started':
      return 'working';
    case 'completed':
      return 'done';
    case 'failed':
      return 'failed';
  }
}

/** Compact metadata line shown next to a finished divider, when token data exists. */
export function compactionTokensSummary(view: CompactionView): string {
  if (view.tokensBefore !== undefined && view.tokensAfter !== undefined) {
    return `${formatCount(view.tokensBefore)} \u2192 ${formatCount(view.tokensAfter)} tokens`;
  }
  if (view.kind === 'started' && view.tokensBefore !== undefined && view.ceiling !== undefined) {
    return `${formatCount(view.tokensBefore)} / ${formatCount(view.ceiling)} tokens`;
  }
  if (view.tokensAfter !== undefined) return `${formatCount(view.tokensAfter)} tokens`;
  return '';
}

/** Markdown heading titles present in a compacted summary, for outline/tests. */
export function compactionSummaryHeadings(summary: unknown): string[] {
  const body = formatCompactionSummary(summary);
  const headings: string[] = [];
  for (const line of body.split('\n')) {
    const match = /^\s{0,3}#{1,6}\s+(.+?)\s*#*\s*$/.exec(line);
    if (match?.[1]) headings.push(match[1].trim());
  }
  return headings;
}

/** True only for the exact normalized `/compact` command text. */
export function isCompactCommandText(value: unknown): boolean {
  return typeof value === 'string' && value.trim().toLowerCase() === '/compact';
}

/** Divider view for a pending `/compact` input row. */
export function queuedCompaction(reason = 'manual'): CompactionView {
  return { kind: 'queued', reason };
}

/** Pending-row display: `/compact` renders as a compaction divider, not prompt text. */
export function pendingQueueDisplay(value: unknown): { compact: boolean; label: string } {
  const compact = isCompactCommandText(value);
  return {
    compact,
    label: compact ? 'Session compaction queued' : text(value).trim(),
  };
}

/**
 * Chooses queue-vs-idle delivery for `/compact`: active turns, streaming turns,
 * a detached-window busy flag or any queued input all require inbox admission.
 */
export function compactDelivery(options: {
  busy?: boolean;
  streaming?: boolean;
  remoteBusy?: boolean;
  pendingCount?: number;
}): 'queue' | 'send' {
  const waiting =
    options.busy === true ||
    options.streaming === true ||
    options.remoteBusy === true ||
    (options.pendingCount ?? 0) > 0;
  return waiting ? 'queue' : 'send';
}

/** Builds the `/compact` request body accepted by both ask and inbox routes. */
export function compactRequestPayload(
  history: AssistantMessage[] = [],
  extra: Partial<AssistantRequest> = {}
): AssistantRequest {
  return {
    fnId: '',
    question: '/compact',
    history,
    include: [],
    agentLoop: true,
    command: 'compact',
    ...extra,
  };
}

/** Automatic compaction defaults to on; only an explicit false disables it. */
export function normalizeAutoCompaction(value: unknown): boolean {
  return value === false ? false : DEFAULT_AUTO_COMPACTION;
}

/** Normalizes a percentage buffer like `15%` or `15`; invalid values use 15%. */
export function normalizeCompactionBuffer(value: unknown): string {
  const raw =
    typeof value === 'number' && Number.isFinite(value)
      ? `${value}%`
      : typeof value === 'string'
        ? value.trim()
        : '';
  if (!raw) return DEFAULT_COMPACTION_BUFFER;
  const match = /^(\d{1,3})%?$/.exec(raw);
  if (!match?.[1]) return DEFAULT_COMPACTION_BUFFER;
  const percent = Number(match[1]);
  if (!Number.isFinite(percent) || percent <= 0 || percent >= 100) {
    return DEFAULT_COMPACTION_BUFFER;
  }
  return `${percent}%`;
}

/** Normalizes the verbatim-token tail kept after compaction; invalid uses 15000. */
export function normalizeCompactionKeepTokens(value: unknown): number {
  const parsed =
    typeof value === 'number'
      ? value
      : typeof value === 'string' && value.trim()
        ? Number(value)
        : Number.NaN;
  if (!Number.isFinite(parsed) || parsed < 0) return DEFAULT_COMPACTION_KEEP_TOKENS;
  return Math.min(Math.trunc(parsed), 100_000_000);
}

/** Accepts a positive detected context window; anything else means fallback. */
export function normalizeContextWindow(value: unknown): number | null {
  const parsed =
    typeof value === 'number'
      ? value
      : typeof value === 'string' && value.trim()
        ? Number(value)
        : Number.NaN;
  if (!Number.isFinite(parsed) || parsed <= 0) return null;
  return Math.trunc(parsed);
}

/** Display info for the auto-detected context window (or the 200K fallback). */
export function contextWindowInfo(value: unknown): {
  tokens: number;
  detected: boolean;
  label: string;
} {
  const detectedWindow = normalizeContextWindow(value);
  if (detectedWindow !== null) {
    return {
      tokens: detectedWindow,
      detected: true,
      label: `Auto \u00b7 ${formatCount(detectedWindow)} tokens (detected)`,
    };
  }
  return {
    tokens: CONTEXT_WINDOW_FALLBACK,
    detected: false,
    label: `Auto \u00b7 ${formatCount(CONTEXT_WINDOW_FALLBACK)} tokens (using ${formatCount(
      CONTEXT_WINDOW_FALLBACK
    )} fallback)`,
  };
}

/** Short display label for AI Settings; mirrors the row's `Context window` heading. */
export function contextWindowLabel(value: unknown): string {
  return contextWindowInfo(value).label;
}
