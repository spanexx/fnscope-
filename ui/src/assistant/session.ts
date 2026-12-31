/**
 * Pure helpers for layer-5 session UI: archive hydration, `@m<N>` insertion and
 * the AI ceiling/mode controls. Kept DOM-free so every rule is unit-testable.
 */
import type {
  AiSettings,
  AssistantAction,
  AssistantCompactionMode,
  AssistantMessageStatus,
  AssistantSessionResponse,
  AssistantTokenCeiling,
  WatcherSessionResponse,
} from '../types/index';
import { hydrateActionChips, type ActionChip } from './actions';
import {
  normalizeAutoCompaction,
  normalizeCompactionBuffer,
  normalizeCompactionKeepTokens,
} from './compactionFormat';
import type { Turn } from './AssistantProvider';

/** Ceilings the server accepts; a stale value falls back to 200K. */
export const TOKEN_CEILINGS: AssistantTokenCeiling[] = [16000, 50000, 200000];

/**
 * Shortens a long external engine session id for compact display.
 * Full ids remain available via copy/title so nothing is lost.
 */
export function shortenSessionId(value: string): string {
  const id = value.trim();
  if (!id) return '';
  if (id.length <= 16) return id;
  return `${id.slice(0, 10)}\u2026${id.slice(-4)}`;
}

/** Human-readable engine name for runtime pills and session logs. */
export function engineDisplayName(id: string | null | undefined): string {
  switch ((id ?? '').trim()) {
    case '':
      return 'Auto';
    case 'opencode':
      return 'OpenCode';
    case 'builtin':
      return 'Built-in';
    default:
      return id ?? 'Auto';
  }
}

/** Only the Built-in engine uses fnscope's prompt budget; external engines own context. */
export function engineManagesOwnContext(engineId: string | null | undefined): boolean {
  const id = (engineId ?? '').trim();
  return id !== '' && id !== 'builtin';
}

/** Thinking choices shown for a model: Default plus only advertised variants. */
export function thinkingOptions(advertised: readonly string[] | undefined): string[] {
  const out = ['default'];
  for (const raw of advertised ?? []) {
    const value = raw.trim().toLowerCase();
    if (value && value !== 'default' && !out.includes(value)) out.push(value);
  }
  return out;
}

/** Keeps a selected thinking value only when the current model advertises it. */
export function normalizeThinking(
  value: string | null | undefined,
  options: readonly string[]
): string {
  const candidate = (value ?? '').trim().toLowerCase();
  return candidate && options.includes(candidate) ? candidate : 'default';
}

/** Label for the context ceiling now that it only governs the Built-in engine. */
export const PROMPT_BUDGET_LABEL = 'fnscope prompt budget';
/** Compaction modes the server accepts; a stale value falls back to deterministic. */
export const COMPACTION_MODES: AssistantCompactionMode[] = ['deterministic', 'llm'];
export const DEFAULT_TOKEN_CEILING: AssistantTokenCeiling = 200000;
export const DEFAULT_COMPACTION_MODE: AssistantCompactionMode = 'deterministic';

/** Session budget controls shared by the dialog and the scoped settings route. */
export interface AssistantSessionSettings {
  tokenCeiling: AssistantTokenCeiling;
  compactionMode: AssistantCompactionMode;
  autoCompaction: boolean;
  compactionBuffer: string;
  compactionKeepTokens: number;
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
  settings: Pick<
    AiSettings,
    'tokenCeiling' | 'compactionMode' | 'autoCompaction' | 'compactionBuffer' | 'compactionKeepTokens'
  >
): AssistantSessionSettings {
  return {
    tokenCeiling: normalizeTokenCeiling(settings.tokenCeiling),
    compactionMode: normalizeCompactionMode(settings.compactionMode),
    autoCompaction: normalizeAutoCompaction(settings.autoCompaction),
    compactionBuffer: normalizeCompactionBuffer(settings.compactionBuffer),
    compactionKeepTokens: normalizeCompactionKeepTokens(settings.compactionKeepTokens),
  };
}

/** Exact body the scoped settings route expects. */
export function sessionSettingsPayload(
  tokenCeiling: unknown,
  compactionMode: unknown,
  autoCompaction?: unknown,
  compactionBuffer?: unknown,
  compactionKeepTokens?: unknown
): AssistantSessionSettings {
  return {
    tokenCeiling: normalizeTokenCeiling(tokenCeiling),
    compactionMode: normalizeCompactionMode(compactionMode),
    autoCompaction: normalizeAutoCompaction(autoCompaction),
    compactionBuffer: normalizeCompactionBuffer(compactionBuffer),
    compactionKeepTokens: normalizeCompactionKeepTokens(compactionKeepTokens),
  };
}

/**
 * Restores archived chips for read-only display. Pre-bridge turns that stopped
 * for confirmation stay labelled as historical pending actions and can never run.
 */
export function restoreActionChips(
  raw: AssistantAction[] | undefined,
  status: AssistantMessageStatus
): ActionChip[] {
  const chips = hydrateActionChips(raw);
  if (!chips.length) return [];
  if (status === 'complete') return chips;
  if (status !== 'awaiting_confirmation') return [];
  return chips.map((chip) => ({
    ...chip,
    status: 'queued' as const,
    message: `Historical action · ${chip.envelope.verb}.${chip.envelope.action}`,
  }));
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

/** Maps one archived row to a drawer turn while keeping its persisted metadata. */
function archiveMessageToTurn(
  message: AssistantSessionResponse['messages'][number],
  content = message.content
): Turn {
  const actions = restoreActionChips(message.actions, message.status);
  return {
    id: message.seq,
    role: message.role,
    content,
    seq: message.seq,
    status: message.status,
    ...(message.model ? { model: message.model } : {}),
    ...(message.usage ? { usage: message.usage } : {}),
    ...(typeof message.durationMs === 'number' && message.durationMs > 0
      ? { durationMs: message.durationMs }
      : {}),
    ...(message.origin ? { origin: message.origin } : {}),
    ...(actions.length ? { actions } : {}),
    ...(message.role === 'user' && message.replyToSeq
      ? {
          replyTo: {
            seq: message.replyToSeq,
            snippet: message.replySnippet ?? '',
          },
        }
      : {}),
  };
}

/**
 * Builds the lossless export conversation: every archived row, including
 * focus-hidden history and empty placeholders, with live state overlaid.
 * Unarchived optimistic turns are appended and paired with their archived row
 * by role and text so a just-accepted prompt never exports twice.
 */
export function mergeArchiveForExport(
  response: AssistantSessionResponse,
  liveTurns: Turn[]
): Turn[] {
  const entries = [...response.messages]
    .sort((left, right) => left.seq - right.seq)
    .map((message) => ({
      turn: archiveMessageToTurn(message),
      overlaid: false,
    }));
  const bySeq = new Map<string, (typeof entries)[number]>();
  for (const entry of entries) {
    if (typeof entry.turn.seq === 'number') {
      bySeq.set(`${entry.turn.seq}:${entry.turn.role}`, entry);
    }
  }
  const overlay = (archived: Turn, live: Turn): Turn => ({
    ...archived,
    ...(live.content && !archived.content ? { content: live.content } : {}),
    ...(live.context ? { context: live.context } : {}),
    ...(live.mentions ? { mentions: live.mentions } : {}),
    ...(live.replyTo && !archived.replyTo ? { replyTo: live.replyTo } : {}),
    ...(live.events ? { events: live.events } : {}),
    ...(live.childScopes ? { childScopes: live.childScopes } : {}),
    ...(live.actions?.length && !archived.actions?.length
      ? { actions: live.actions }
      : {}),
    ...(live.viewport ? { viewport: true } : {}),
  });
  for (const live of liveTurns) {
    if (typeof live.seq !== 'number') continue;
    const entry = bySeq.get(`${live.seq}:${live.role}`);
    if (!entry) continue;
    entry.turn = overlay(entry.turn, live);
    entry.overlaid = true;
  }
  const extras: Turn[] = [];
  for (const live of [...liveTurns].reverse()) {
    if (typeof live.seq === 'number') continue;
    const text = (
      live.role === 'user' ? stripActiveContext(live.content) : live.content
    ).trim();
    let match: (typeof entries)[number] | undefined;
    for (let index = entries.length - 1; index >= 0; index -= 1) {
      const entry = entries[index];
      if (entry.overlaid || entry.turn.role !== live.role) continue;
      const archivedText = (
        entry.turn.role === 'user'
          ? stripActiveContext(entry.turn.content)
          : entry.turn.content
      ).trim();
      if (archivedText === text) {
        match = entry;
        break;
      }
    }
    if (match) {
      match.turn = overlay(match.turn, live);
      match.overlaid = true;
    } else {
      extras.unshift(live);
    }
  }
  return [...entries.map((entry) => entry.turn), ...extras];
}

/**
 * Maps archived messages to drawer turns. The Clear Working Focus boundary hides
 * older turns from the working view without deleting them from SQLite.
 */
export function hydrateConversation(
  response: AssistantSessionResponse,
  includeEmptyInterrupted = false
): HydratedConversation {
  const focusSeq = Number.isFinite(response.session.focusSeq)
    ? Math.max(0, Math.trunc(response.session.focusSeq))
    : 0;
  const turns: Turn[] = [];
  let nextId = 0;
  const ordered = [...response.messages].sort((left, right) => left.seq - right.seq);
  for (const message of ordered) {
    nextId = Math.max(nextId, message.seq + 1);
    if (message.seq <= focusSeq) continue;
    const content =
      message.role === 'user' ? stripActiveContext(message.content) : message.content;
    // Keep an in-progress streaming turn: its scope events may include the
    // pending approval card. Stopped/error turns stay so reload shows the
    // reason; only empty normal placeholders are hidden.
    if (
      message.role === 'assistant' &&
      !content.trim() &&
      !message.actions?.length &&
      message.status !== 'streaming' &&
      !stoppedStatus(message.status) &&
      !(includeEmptyInterrupted && message.status === 'interrupted')
    ) {
      continue;
    }
    turns.push(archiveMessageToTurn(message, content));
  }
  return { turns, nextId, focusSeq };
}

/** Archived assistant statuses that stopped without finishing normally. */
function stoppedStatus(status: AssistantMessageStatus | undefined): boolean {
  return (
    status === 'interrupted' ||
    status === 'cancelled' ||
    status === 'error' ||
    status === 'failed'
  );
}

/**
 * Drops empty stopped assistant rows only after scope events are attached;
 * a stopped turn with error prose or a visible trace must remain renderable.
 */
export function pruneEmptyInterruptedTurns(turns: Turn[]): Turn[] {
  return turns.filter((turn) => {
    if (turn.role !== 'assistant' || !stoppedStatus(turn.status)) return true;
    return Boolean(
      turn.content.trim() ||
        turn.actions?.length ||
        turn.events?.length ||
        Object.keys(turn.childScopes ?? {}).length
    );
  });
}

/**
 * Maps one watcher owner-session transcript to turns without applying the main
 * conversation's focus boundary, so the assistant viewer matches the watcher
 * dialog's complete message history.
 */
export function hydrateWatcherTurns(response: WatcherSessionResponse): Turn[] {
  return response.messages.map((message) =>
    archiveMessageToTurn(
      message,
      message.role === 'user' ? stripActiveContext(message.content) : message.content
    )
  );
}

/**
 * Reconciles archived turns over the rendered conversation. A live SSE
 * placeholder takes the durable final content, metadata and origin once the
 * server archives it; watcher-authored user turns missing locally are inserted
 * in sequence order. Human optimistic turns without a seq are left alone.
 */
export function mergeArchivedTurns(
  previous: Turn[],
  archived: Turn[],
  allocateId: () => number
): Turn[] {
  const byKey = new Map<string, Turn>();
  for (const turn of archived) {
    if (typeof turn.seq !== 'number') continue;
    byKey.set(`${turn.seq}:${turn.role}`, turn);
  }
  const present = new Set<string>();
  let changed = false;
  let next = previous.map((turn) => {
    if (typeof turn.seq !== 'number') return turn;
    const key = `${turn.seq}:${turn.role}`;
    present.add(key);
    const source = byKey.get(key);
    if (!source) return turn;
    const merged: Turn = { ...turn };
    let turnChanged = false;
    if (source.origin && merged.origin !== source.origin) {
      merged.origin = source.origin;
      turnChanged = true;
    }
    const placeholder =
      merged.role === 'assistant' &&
      !merged.content.trim() &&
      (merged.status === 'streaming' || merged.status === undefined);
    const archiveFinal = source.status !== undefined && source.status !== 'streaming';
    const streaming = merged.status === 'streaming';
    if (placeholder || (streaming && archiveFinal)) {
      if (source.content && source.content !== merged.content) {
        merged.content = source.content;
        turnChanged = true;
      }
      if (archiveFinal) {
        if (source.status && source.status !== merged.status) {
          merged.status = source.status;
          turnChanged = true;
        }
        if (source.actions?.length) {
          merged.actions = source.actions;
          turnChanged = true;
        }
        if (source.model !== undefined) merged.model = source.model;
        if (source.usage !== undefined) merged.usage = source.usage;
        if (source.durationMs !== undefined) merged.durationMs = source.durationMs;
      }
    }
    if (!turnChanged) return turn;
    changed = true;
    return merged;
  });

  for (const turn of [...archived].sort((left, right) => (left.seq ?? 0) - (right.seq ?? 0))) {
    const seq = turn.seq;
    if (typeof seq !== 'number') continue;
    const key = `${seq}:${turn.role}`;
    if (present.has(key)) continue;
    // Only watcher-authored user rows arrive without a local ask; assistant
    // rows may be the missing durable half of any turn.
    if (turn.role === 'user' && !turn.origin) continue;
    present.add(key);
    const addition: Turn = { ...turn, id: allocateId() };
    // Ignore unsequenced optimistic turns: a newly archived assistant scope must
    // land after a just-sent local prompt, never above it.
    const before = next.findIndex(
      (existing) => typeof existing.seq === 'number' && existing.seq > seq
    );
    if (before === -1) next = [...next, addition];
    else next = [...next.slice(0, before), addition, ...next.slice(before)];
    changed = true;
  }
  return changed ? next : previous;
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
