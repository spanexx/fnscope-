/**
 * Pure transient switch-notice rules. Model, effort, agent, runtime, tool-mode
 * and profile switches render an inline timeline divider (like OpenCode's
 * "Switched effort to High") that auto-dismisses after a short hold.
 */
import { engineDisplayName } from './session';
import { variantLabel } from '../ai/models';
import { TOOL_MODE_LABEL } from './toolMode';

/** How long one inline switch divider stays visible. */
export const SWITCH_NOTICE_TTL_MS = 4500;
/** Keep the stream row lightweight; only the newest notices stay visible. */
export const SWITCH_NOTICE_LIMIT = 4;

export type SwitchNoticeKind =
  | 'runtime'
  | 'model'
  | 'effort'
  | 'agent'
  | 'toolMode'
  | 'profile';

export interface SwitchNoticeInput {
  kind: SwitchNoticeKind;
  value: string;
}

export interface SwitchNoticeEntry {
  id: number;
  kind: SwitchNoticeKind;
  label: string;
  at: number;
}

/** One-line label matching OpenCode's "Switched <thing> to <value>" copy. */
export function switchNoticeLabel(kind: SwitchNoticeKind, value: string): string {
  switch (kind) {
    case 'runtime':
      return `Switched runtime to ${engineDisplayName(value)}`;
    case 'model':
      return `Switched model to ${value.trim() || 'model'}`;
    case 'effort':
      return `Switched effort to ${variantLabel(value)}`;
    case 'agent':
      return `Switched agent to ${value === 'plan' ? 'Plan' : 'Build'}`;
    case 'toolMode':
      return `Switched tool mode to ${TOOL_MODE_LABEL[value as keyof typeof TOOL_MODE_LABEL] ?? value}`;
    case 'profile':
      return `Switched profile to ${value.trim() || 'profile'}`;
  }
}

/** Builds new entries with caller-owned monotonic ids. */
export function buildSwitchNotices(
  inputs: readonly SwitchNoticeInput[],
  nextId: () => number,
  now = Date.now()
): SwitchNoticeEntry[] {
  return inputs.map((input) => ({
    id: nextId(),
    kind: input.kind,
    label: switchNoticeLabel(input.kind, input.value),
    at: now,
  }));
}

/** Appends new notices and keeps only the newest `limit`. */
export function mergeSwitchNotices(
  current: readonly SwitchNoticeEntry[],
  added: readonly SwitchNoticeEntry[],
  limit = SWITCH_NOTICE_LIMIT
): SwitchNoticeEntry[] {
  const combined = [...current, ...added];
  return combined.slice(Math.max(0, combined.length - Math.max(1, limit)));
}

/** Drops dismissed/failed switch notices by id. */
export function removeSwitchNotices(
  current: readonly SwitchNoticeEntry[],
  ids: ReadonlySet<number>
): SwitchNoticeEntry[] {
  return current.filter((entry) => !ids.has(entry.id));
}
