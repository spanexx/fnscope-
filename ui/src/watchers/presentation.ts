/** Watcher labels, countdown/sticker summaries, message badges and run notices. */
import type {
  AssistantMessageStatus,
  WatcherCountdown,
  WatcherMode,
  WatcherRunResponse,
  WatcherScopeView,
} from './types';
import { watcherVerdictLabel } from './verdict';

/** Human label for one watcher mode. */
export function watcherModeLabel(mode: WatcherMode): string {
  switch (mode) {
    case 'auto_continue':
      return 'Auto-continue';
    case 'audit_only':
      return 'Audit only';
    case 'nudge':
    default:
      return 'Nudge';
  }
}

/** Display order of the 3-way mode segmented control. */
export const WATCHER_MODES: readonly WatcherMode[] = [
  'audit_only',
  'nudge',
  'auto_continue',
];

/** Audit-only runs never trigger follow-up turns, so countdown fields dim. */
export function watcherModeDimsSchedule(mode: WatcherMode): boolean {
  return mode === 'audit_only';
}

/** Watcher id behind a `watcher:<id>` origin stamp, or null for human turns. */
export function watcherOriginId(origin: string | undefined): string | null {
  const trimmed = (origin ?? '').trim();
  const prefix = 'watcher:';
  if (!trimmed.toLowerCase().startsWith(prefix)) return null;
  const id = trimmed.slice(prefix.length).trim();
  return id || null;
}

/** Badge text for a watcher-authored turn; named when the profile is known. */
export function watcherOriginLabel(
  origin: string | undefined,
  names: Readonly<Record<string, string | undefined>> = {}
): string | null {
  const id = watcherOriginId(origin);
  if (!id) return null;
  const name = (names[id] ?? '').trim();
  return name ? `Watcher \u00b7 ${name}` : `Watcher ${id}`;
}

/** Whole-second countdown as `m:ss`, clamped to zero. */
export function countdownClock(remainingSeconds: number): string {
  const total = Number.isFinite(remainingSeconds)
    ? Math.max(0, Math.ceil(remainingSeconds))
    : 0;
  const minutes = Math.floor(total / 60);
  const seconds = total % 60;
  return `${minutes}:${String(seconds).padStart(2, '0')}`;
}

/** Fraction of a countdown still remaining, as a whole percent in 0..100. */
export function watcherCountdownPercent(
  countdown: Pick<WatcherCountdown, 'remainingSeconds' | 'totalSeconds'>
): number {
  const total = Math.max(0, countdown.totalSeconds);
  if (total === 0) return 0;
  const remaining = Math.max(0, Math.min(countdown.remainingSeconds, total));
  return Math.round((remaining / total) * 100);
}

/** Human label for why a pending auto-continue stopped. */
export function watcherStopLabel(reason: string): string {
  switch (reason.trim()) {
    case 'halt':
      return 'Halted';
    case 'activity':
      return 'Paused by activity';
    case 'paused':
      return 'Paused';
    case 'cancelled':
      return 'Cancelled';
    case 'take_over':
      return 'Taken over';
    case 'human':
      return 'Human turn';
    case 'turn_limit':
      return 'Turn limit';
    case 'dispatch_failed':
      return 'Dispatch failed';
    case 'disabled':
      return 'Disabled';
    case 'deduped':
      return 'Deduped';
    case 'satisfied':
      return 'Already done';
    case 'stale':
      return 'Stale';
    case 'superseded':
      return 'Superseded';
    case 'claim_lost':
      return 'Claim lost';
    case 'expired':
      return 'Expired';
    default:
      return 'Stopped';
  }
}

/** Tone for a stop notice: halts and failures read as errors, the rest warn. */
export function watcherStopTone(reason: string): 'err' | 'warn' {
  return reason === 'halt' ||
    reason === 'dispatch_failed' ||
    reason === 'turn_limit' ||
    reason === 'claim_lost'
    ? 'err'
    : 'warn';
}

/** Collapsed sticker status derived from the live scope rows. */
export function watcherStickerSummary(rows: readonly WatcherScopeView[]): {
  total: number;
  enabled: number;
  running: boolean;
  paused: boolean;
  active: boolean;
  alert: boolean;
  tone: 'err' | 'active' | 'warn' | 'ok' | 'idle';
} {
  const total = rows.length;
  const enabled = rows.filter((row) => row.enabled).length;
  const running = rows.some((row) => row.countdown?.state === 'running');
  const paused = !running && rows.some((row) => row.countdown?.state === 'paused');
  const alert = rows.some(
    (row) => row.stop !== undefined && watcherStopTone(row.stop.reason) === 'err'
  );
  return {
    total,
    enabled,
    running,
    paused,
    active: running,
    alert,
    tone: alert ? 'err' : running ? 'active' : paused ? 'warn' : enabled > 0 ? 'ok' : 'idle',
  };
}

/**
 * Watcher the sticker opens: running countdown, paused countdown, any stop,
 * first enabled profile, then first row. Returning null means no profiles.
 */
export function watcherStickerTargetId(
  rows: readonly WatcherScopeView[]
): string | null {
  const running = rows.find((row) => row.countdown?.state === 'running');
  if (running) return running.profile.id;
  const paused = rows.find((row) => row.countdown?.state === 'paused');
  if (paused) return paused.profile.id;
  const stopped = rows.find((row) => Boolean(row.stop));
  if (stopped) return stopped.profile.id;
  const enabled = rows.find((row) => row.enabled);
  if (enabled) return enabled.profile.id;
  return rows[0]?.profile.id ?? null;
}

/** Human label for a persisted transcript message's lifecycle. */
export function watcherMessageStatusLabel(status: AssistantMessageStatus): string {
  switch (status) {
    case 'streaming':
      return 'Streaming';
    case 'awaiting_confirmation':
      return 'Awaiting confirmation';
    case 'interrupted':
      return 'Interrupted';
    case 'complete':
    default:
      return 'Complete';
  }
}

/** Badge tone for a transcript message; only an interrupted turn is an error. */
export function watcherMessageStatusTone(
  status: AssistantMessageStatus
): 'neutral' | 'accent' | 'warn' | 'err' {
  switch (status) {
    case 'streaming':
      return 'accent';
    case 'awaiting_confirmation':
      return 'warn';
    case 'interrupted':
      return 'err';
    case 'complete':
    default:
      return 'neutral';
  }
}

/**
 * Manual-run notice for settings. A halted run keeps its fail-closed headline
 * and appends the first error finding detail so provider failures are visible.
 */
export function watcherRunNotice(name: string, run: WatcherRunResponse): string {
  const rationale = run.rationale.trim().replace(/\.$/, '');
  const base = `Ran ${name}: ${watcherVerdictLabel(run.verdict)}${
    rationale ? ` \u2014 ${rationale}` : ''
  }.`;
  if (run.verdict !== 'halt') return base;
  const detail = (run.findings ?? [])
    .filter((finding) => finding.severity === 'error')
    .map((finding) => finding.detail.trim())
    .find(Boolean);
  if (!detail || base.includes(detail)) return base;
  const clipped = detail.length > 240 ? `${detail.slice(0, 237)}\u2026` : detail;
  return `${base} ${clipped}`;
}
