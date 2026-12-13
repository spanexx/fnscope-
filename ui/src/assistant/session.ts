/**
 * Pure helpers for layer-5 session UI: archive hydration, `@m<N>` insertion and
 * the AI ceiling/mode controls. Kept DOM-free so every rule is unit-testable.
 */
import { isDestructiveEnvelope } from '../actions/types';
import type {
  AiSettings,
  AssistantAction,
  AssistantCompactionMode,
  AssistantMessageStatus,
  AssistantSessionResponse,
  AssistantTokenCeiling,
} from '../lib/types';
import { hydrateActionChips, type ActionChip } from './actions';
import type { Turn } from './AssistantProvider';

/** Ceilings the server accepts; a stale value falls back to 50K. */
export const TOKEN_CEILINGS: AssistantTokenCeiling[] = [16000, 50000, 100000];
/** Compaction modes the server accepts; a stale value falls back to deterministic. */
export const COMPACTION_MODES: AssistantCompactionMode[] = ['deterministic', 'llm'];
export const DEFAULT_TOKEN_CEILING: AssistantTokenCeiling = 50000;
export const DEFAULT_COMPACTION_MODE: AssistantCompactionMode = 'deterministic';

/** Session budget controls shared by the dialog and the scoped settings route. */
export interface AssistantSessionSettings {
  tokenCeiling: AssistantTokenCeiling;
  compactionMode: AssistantCompactionMode;
}

/** Keeps an arbitrary persisted/loaded ceiling inside the server's closed set. */
export function normalizeTokenCeiling(value: unknown): AssistantTokenCeiling {
  return TOKEN_CEILINGS.includes(value as AssistantTokenCeiling)
    ? (value as AssistantTokenCeiling)
    : DEFAULT_TOKEN_CEILING;
}

/** Keeps an arbitrary persisted/loaded mode inside the server's closed set. */
export function normalizeCompactionMode(value: unknown): AssistantCompactionMode {
  return COMPACTION_MODES.includes(value as AssistantCompactionMode)
    ? (value as AssistantCompactionMode)
    : DEFAULT_COMPACTION_MODE;
}

/** Initializes the dialog controls from the ai.json view. */
export function sessionSettingsFromAi(
  settings: Pick<AiSettings, 'tokenCeiling' | 'compactionMode'>
): AssistantSessionSettings {
  return {
    tokenCeiling: normalizeTokenCeiling(settings.tokenCeiling),
    compactionMode: normalizeCompactionMode(settings.compactionMode),
  };
}

/** Exact body the scoped settings route expects. */
export function sessionSettingsPayload(
  tokenCeiling: unknown,
  compactionMode: unknown
): AssistantSessionSettings {
  return {
    tokenCeiling: normalizeTokenCeiling(tokenCeiling),
    compactionMode: normalizeCompactionMode(compactionMode),
  };
}

/**
 * Rebinds archived chips to the point where the turn stopped. The server cannot
 * observe chip outcomes, so everything before the first destructive envelope is
 * done, that envelope waits for consent, and later chips stay queued.
 */
export function restoreActionChips(
  raw: AssistantAction[] | undefined,
  status: AssistantMessageStatus
): ActionChip[] {
  const chips = hydrateActionChips(raw);
  if (!chips.length) return [];
  if (status === 'complete') {
    return chips.map((chip) => ({ ...chip, status: 'done' as const }));
  }
  if (status !== 'awaiting_confirmation') return [];
  let stopped = false;
  return chips.map((chip) => {
    if (stopped) return { ...chip, status: 'queued' as const };
    if (isDestructiveEnvelope(chip.envelope)) {
      stopped = true;
      return { ...chip, status: 'confirmation-required' as const };
    }
    return { ...chip, status: 'done' as const };
  });
}

/** Hydrated turns plus the next free local id, so later asks cannot collide. */
export interface HydratedConversation {
  turns: Turn[];
  nextId: number;
  /** Turns at or below this boundary stay in SQLite but out of the working view. */
  focusSeq: number;
}

/**
 * Removes the hidden blocks that 0.16.1 and older prefixed into a user turn.
 *
 * The server now keeps Active context and mention focus in the prompt tail, but
 * already-archived messages still carry them. Hydration and history both pass user
 * text through this helper, so legacy rows can never leak into a bubble.
 */
const LEGACY_CONTEXT_PREFIX =
  /^(?:(?:Active context:|The user explicitly mentioned:)[^\n]*(?:\n+|$))+/i;

/** Returns only what the user typed, without any legacy context prefix. */
export function stripActiveContext(content: string): string {
  return content.replace(LEGACY_CONTEXT_PREFIX, '').trimStart();
}

/**
 * Maps archived messages to drawer turns. The Clear Working Focus boundary hides
 * older turns from the working view without deleting them from SQLite.
 */
export function hydrateConversation(response: AssistantSessionResponse): HydratedConversation {
  const focusSeq = Number.isFinite(response.session.focusSeq)
    ? Math.max(0, Math.trunc(response.session.focusSeq))
    : 0;
  const turns: Turn[] = [];
  let nextId = 0;
  for (const message of response.messages) {
    nextId = Math.max(nextId, message.seq + 1);
    if (message.seq <= focusSeq) continue;
    const content =
      message.role === 'user' ? stripActiveContext(message.content) : message.content;
    // A streaming placeholder that never got an answer is not a rendered turn.
    if (message.role === 'assistant' && !content.trim() && !message.actions?.length) {
      continue;
    }
    const actions = restoreActionChips(message.actions, message.status);
    turns.push({
      id: message.seq,
      role: message.role,
      content,
      seq: message.seq,
      status: message.status,
      ...(actions.length ? { actions } : {}),
      ...(message.role === 'user' && message.replyToSeq
        ? {
            replyTo: {
              seq: message.replyToSeq,
              snippet: message.replySnippet ?? '',
            },
          }
        : {}),
    });
  }
  return { turns, nextId, focusSeq };
}

/**
 * Appends `@m<seq> ` to the shared composer. It keeps an existing draft intact and
 * returns the text unchanged for a missing or invalid reference.
 */
export function insertMessageRef(text: string, seq: number | null | undefined): string {
  if (typeof seq !== 'number' || !Number.isFinite(seq) || seq <= 0) return text;
  const ref = `@m${Math.trunc(seq)} `;
  const trimmed = text.replace(/\s+$/, '');
  return trimmed ? `${trimmed} ${ref}` : ref;
}
