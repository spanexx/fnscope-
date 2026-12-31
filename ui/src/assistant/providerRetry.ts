/**
 * Pure projection for live provider retry events. Kept DOM-free so the
 * retrying/resolved notice contract is testable without React.
 */

/** Waiting for the next provider attempt or recovered after retries. */
export type ProviderRetryPhase = 'waiting' | 'resolved';

/** One live provider retry notice derived from a `ProviderRetry*` event. */
export interface ProviderRetryView {
  phase: ProviderRetryPhase;
  /** One-line banner copy, including attempt/delay/reason or retry count. */
  label: string;
  /** Failed request number that triggered this wait (1-based). */
  attempt: number;
  /** Total request budget including the first attempt. */
  maxAttempts: number;
  /** Scheduled wait before the next request. */
  delayMs: number;
  /** Concise sanitized failure reason. */
  reason: string;
  /** Number of retries recovered on a `resolved` notice. */
  retries: number;
}

function text(value: unknown): string {
  return typeof value === 'string' ? value.trim() : '';
}

function count(value: unknown): number {
  const parsed = typeof value === 'number' ? value : Number(value);
  return Number.isFinite(parsed) && parsed > 0 ? Math.floor(parsed) : 0;
}

/** Formats a retry wait compactly: `400ms`, `4s`, or `1.5s`. */
export function formatRetryDelay(delayMs: number): string {
  const ms = Number.isFinite(delayMs) ? Math.max(0, Math.round(delayMs)) : 0;
  if (ms < 1000) return `${ms}ms`;
  const seconds = ms / 1000;
  return Number.isInteger(seconds) ? `${seconds}s` : `${seconds.toFixed(1)}s`;
}

/** Converts one live `ProviderRetry*` event payload into a notice, or null. */
export function providerRetryNotice(
  kind: string,
  payload: Record<string, unknown>
): ProviderRetryView | null {
  if (kind === 'ProviderRetrying') {
    const attempt = count(payload.attempt);
    const maxAttempts = count(payload.maxAttempts);
    if (!attempt || maxAttempts < 2) return null;
    const delayMs = count(payload.delayMs);
    const reason = text(payload.reason) || 'connection error';
    const delay = formatRetryDelay(delayMs);
    return {
      phase: 'waiting',
      label: `Attempt ${attempt}/${maxAttempts} — retrying in ${delay} · ${reason}`,
      attempt,
      maxAttempts,
      delayMs,
      reason,
      retries: 0,
    };
  }
  if (kind === 'ProviderRetryResolved') {
    const retries = count(payload.retries);
    if (!retries) return null;
    return {
      phase: 'resolved',
      label: `Provider reconnected after ${retries} ${retries === 1 ? 'retry' : 'retries'}`,
      attempt: 0,
      maxAttempts: 0,
      delayMs: 0,
      reason: '',
      retries,
    };
  }
  return null;
}
