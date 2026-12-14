import type { AssistantAction } from '../lib/types';
import { serializeContextHeader, type ActiveContextHeader } from '../lib/contextHeader';

/** Lifecycle of one historical inline action chip (read-only). */
export type ActionChipStatus =
  | 'queued'
  | 'running'
  | 'done'
  | 'failed'
  | 'confirmation-required'
  | 'cancelled';

/**
 * One rendered historical instruction from an archived pre-bridge answer.
 * Active tools execute only through the server `ToolDispatcher`; chips never run.
 */
export interface ActionChip {
  id: string;
  envelope: AssistantAction;
  status: ActionChipStatus;
  message: string;
  preview?: string;
  error?: string;
  /** Payload returned by a historical done action; terminal verbs use it for the result block. */
  data?: unknown;
}

/** Only a plain object can be normalized; arrays and primitives are ignored. */
function recordOf(value: unknown): Record<string, unknown> | null {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

/** Normalizes one archived action without consulting any validation catalog. */
export function normalizeHistoricalAction(value: unknown): AssistantAction | null {
  const record = recordOf(value);
  if (!record) return null;
  const verb = typeof record.verb === 'string' ? record.verb.trim() : '';
  const action = typeof record.action === 'string' ? record.action.trim() : '';
  if (!verb || !action) return null;
  return {
    verb,
    action,
    args: recordOf(record.args) ?? {},
    ...(typeof record.reason === 'string' && record.reason.trim()
      ? { reason: record.reason.trim() }
      : {}),
  };
}

/**
 * Normalizes archived `actions_json` entries for read-only rendering.
 * A malformed entry is dropped; no historical chip can execute a tool.
 */
export function hydrateActionChips(raw: AssistantAction[] | undefined): ActionChip[] {
  const chips: ActionChip[] = [];
  for (const [index, item] of (raw ?? []).entries()) {
    const envelope = normalizeHistoricalAction(item);
    if (!envelope) continue;
    chips.push({
      id: `action-${index}`,
      envelope,
      status: 'done',
      message: `${envelope.verb}.${envelope.action}`,
    });
  }
  return chips;
}

/** Validated slice of a terminal chip payload used by the result block. */
export interface TerminalChipData {
  status: 'done' | 'awaiting_input' | 'running' | null;
  sessionId: string | null;
  /** §27 result fields: the digest renders first, then the stripped tail. */
  digest: string | null;
  tail: string | null;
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
  const digest =
    typeof record.digest === 'string' && record.digest.trim()
      ? record.digest.trimEnd()
      : null;
  const tail =
    typeof record.tail === 'string' && record.tail.trim()
      ? record.tail.trimEnd()
      : null;
  if (!sessionId && !digest && !tail) return null;
  return { status, sessionId, digest, tail };
}

/**
 * State patch behind Show Terminal; it selects a session but never focuses it.
 */
export function terminalShowState(sessionId: string): {
  terminalOpen: true;
  terminalTab: 'pty';
  terminalSessionId: string;
} {
  return { terminalOpen: true, terminalTab: 'pty', terminalSessionId: sessionId.trim() };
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
