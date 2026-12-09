import {
  isDestructiveEnvelope,
  previewAction,
  serializeContextHeader,
  summarizeAction,
  validateEnvelope,
  type ActionEnvelope,
  type ActionOutcome,
  type ActiveContextHeader,
} from '../actions';
import type { AssistantAction } from '../lib/types';

/** Lifecycle of one inline action chip. */
export type ActionChipStatus =
  | 'queued'
  | 'running'
  | 'done'
  | 'failed'
  | 'confirmation-required'
  | 'cancelled';

/** One rendered instruction from the assistant's answer. */
export interface ActionChip {
  id: string;
  envelope: ActionEnvelope;
  status: ActionChipStatus;
  message: string;
  preview?: string;
  error?: string;
  /** Payload returned by a done handler; terminal verbs use it for the result block. */
  data?: unknown;
}

/**
 * Re-validates every server-supplied action with the UI catalog.
 * A malformed entry is dropped; it never reaches the dispatcher.
 */
export function hydrateActionChips(raw: AssistantAction[] | undefined): ActionChip[] {
  const chips: ActionChip[] = [];
  for (const [index, item] of (raw ?? []).entries()) {
    const parsed = validateEnvelope(item);
    if (!parsed.ok) continue;
    const envelope = parsed.envelope;
    chips.push({
      id: `action-${index}`,
      envelope,
      status: 'queued',
      message: summarizeAction(envelope),
      ...(isDestructiveEnvelope(envelope) ? { preview: previewAction(envelope) } : {}),
    });
  }
  return chips;
}

/** Marks the chip whose handler is about to run. */
export function markChipRunning(chip: ActionChip): ActionChip {
  return { ...chip, status: 'running' };
}

/** Folds one dispatcher outcome back into the chip. */
export function applyChipOutcome(chip: ActionChip, outcome: ActionOutcome): ActionChip {
  if (outcome.status === 'done') {
    return { ...chip, status: 'done', message: outcome.message, data: outcome.data };
  }
  if (outcome.status === 'confirmation-required') {
    return {
      ...chip,
      status: 'confirmation-required',
      message: outcome.message,
      preview: outcome.preview ?? chip.preview,
    };
  }
  return {
    ...chip,
    status: 'failed',
    message: outcome.message,
    error: outcome.error ?? outcome.message,
  };
}

/** Cancels this chip and every instruction that has not started. */
export function cancelChip(chip: ActionChip): ActionChip {
  return { ...chip, status: 'cancelled', message: 'Cancelled' };
}

/** Only a plain object can be a terminal verb result; arrays and primitives are ignored. */
function recordOf(value: unknown): Record<string, unknown> | null {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

/** Validated slice of a terminal chip payload used by the result block. */
export interface TerminalChipData {
  status: 'done' | 'awaiting_input' | 'running' | null;
  sessionId: string | null;
  /** Digest first, then the stripped tail; raw PTY escapes never reach the chat. */
  text: string | null;
}

/** Reads only the fields a terminal chip is allowed to render. */
export function terminalChipData(data: unknown): TerminalChipData | null {
  const record = recordOf(data);
  if (!record) return null;
  const sessionId =
    typeof record.sessionId === 'string' && record.sessionId.trim()
      ? record.sessionId.trim()
      : null;
  const status =
    record.status === 'done' ||
    record.status === 'awaiting_input' ||
    record.status === 'running'
      ? record.status
      : null;
  let text: string | null = null;
  for (const key of ['digest', 'tail', 'text'] as const) {
    const value = record[key];
    if (typeof value === 'string' && value.trim()) {
      text = value.trimEnd();
      break;
    }
  }
  if (!sessionId && !text) return null;
  return { status, sessionId, text };
}

/**
 * Bounded prompt heuristic for a run that reached its timeout without exiting.
 * Exit is always authoritative; this only labels a still-live session for `send`.
 */
const TERMINAL_PROMPT_RE = /(password|continue|\[y\/n\]|\(y\/n\)|press any key|>\s*$)/i;

/** Classifies a timed-out run's tail; never used to kill or close the session. */
export function terminalTimeoutStatus(tail: string): 'awaiting_input' | 'running' {
  return TERMINAL_PROMPT_RE.test(tail) ? 'awaiting_input' : 'running';
}

/** State patch behind Show Terminal; it selects a session but never focuses it. */
export function terminalShowState(sessionId: string): {
  terminalOpen: true;
  terminalTab: 'pty';
  terminalSessionId: string;
} {
  return { terminalOpen: true, terminalTab: 'pty', terminalSessionId: sessionId.trim() };
}

/**
 * A manual key in the target session withdraws consent for a pending send.
 * Non-matching chips and every other verb are returned untouched by the caller.
 */
export function cancelSendOnTakeover(chip: ActionChip, sessionId: string): ActionChip | null {
  const target = sessionId.trim();
  if (!target || chip.status !== 'confirmation-required') return null;
  if (chip.envelope.verb !== 'terminal' || chip.envelope.action !== 'send') return null;
  const chipTarget =
    typeof chip.envelope.args.sessionId === 'string'
      ? chip.envelope.args.sessionId.trim()
      : '';
  if (chipTarget !== target) return null;
  return { ...cancelChip(chip), message: 'You took over this prompt' };
}

/** Appends the compact surface header so an operator turn is grounded. */
export function contextNote(header: ActiveContextHeader | null): string {
  if (!header) return '';
  return `Active context: ${serializeContextHeader(header)}`;
}

/** Clips a spoken summary so a voice reply stays short. */
export function spokenSummary(text: string, limit = 240): string {
  const clean = text
    .replace(/```[\s\S]*?```/g, ' ')
    .replace(/[#*_`>]/g, '')
    .replace(/\s+/g, ' ')
    .trim();
  return clean.length > limit ? `${clean.slice(0, limit - 1)}\u2026` : clean;
}
