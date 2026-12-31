/**
 * Pure merge rules for assistant turns and execution events.
 *
 * Pop-outs receive turns from hydration, the main window and SSE at the same
 * time; every path merges by turn seq/id and event seq so no stream clobbers a
 * newer live turn.
 */
import type { AgentEventView, SessionPendingInput } from '../types/index';
import type { Turn } from './AssistantProvider';
import { stripActiveContext } from './session';

/** Unions pending inbox rows by id so a slow fetch never drops a local enqueue. */
export function mergePendingInputs(
  current: readonly SessionPendingInput[],
  incoming: readonly SessionPendingInput[]
): SessionPendingInput[] {
  if (!incoming.length) return current as SessionPendingInput[];
  const byId = new Map(current.map((item) => [item.id, item]));
  for (const item of incoming) byId.set(item.id, item);
  return [...byId.values()].sort((left, right) => left.seq - right.seq);
}

/** Appends one live SSE frame, replacing a durable seq in place instead of duplicating it. */
export function appendLiveEvent(
  current: readonly AgentEventView[],
  event: AgentEventView
): AgentEventView[] {
  if (event.seq > 0) {
    const index = current.findIndex((entry) => entry.seq === event.seq);
    if (index >= 0) {
      const next = current.slice();
      next[index] = event;
      return next;
    }
  }
  return [...current, event];
}

/** Merges durable events by seq while keeping the fuller live ThoughtDelta stream. */
export function mergeTurnEvents(
  existing: readonly AgentEventView[] | undefined,
  incoming: readonly AgentEventView[] | undefined
): AgentEventView[] | undefined {
  if (!incoming?.length) return existing;
  if (!existing?.length) return [...incoming];
  const bySeq = new Map<number, AgentEventView>();
  for (const event of existing) if (event.seq > 0) bySeq.set(event.seq, event);
  for (const event of incoming) if (event.seq > 0) bySeq.set(event.seq, event);
  const durable = [...bySeq.values()].sort((left, right) => left.seq - right.seq);
  const isLive = (event: AgentEventView) =>
    event.seq <= 0 &&
    (event.kind === 'ThoughtDelta' ||
      event.kind === 'ProviderRetrying' ||
      event.kind === 'ProviderRetryResolved');
  const existingLive = existing.filter(isLive);
  const incomingLive = incoming.filter(isLive);
  const liveSource = incomingLive.length >= existingLive.length ? incomingLive : existingLive;
  const completed = new Set<number>();
  for (const event of durable) {
    if (event.kind !== 'ThoughtCompleted') continue;
    const step = Number(event.payload.step ?? 0);
    if (Number.isFinite(step)) completed.add(step);
  }
  const live = liveSource.filter(
    (event) =>
      event.kind !== 'ThoughtDelta' || !completed.has(Number(event.payload.step ?? 0))
  );
  return [...durable, ...live];
}

/** Seeds the live buffer from archived turns without dropping existing live frames. */
export function seedLiveEvents(
  live: Map<string, AgentEventView[]>,
  turns: readonly Turn[]
): void {
  for (const turn of turns) {
    if (turn.role !== 'assistant' || typeof turn.seq !== 'number') continue;
    const key = `s${turn.seq}`;
    live.set(key, mergeTurnEvents(live.get(key), turn.events) ?? []);
  }
}

/**
 * Stable timeline order: archived turns follow their durable seq, while
 * unsequenced optimistic turns keep their slot so a live assistant scope
 * appended after a prompt can never jump above it.
 */
export function orderTurns(turns: readonly Turn[]): Turn[] {
  if (turns.length < 2) return turns as Turn[];
  const numbered = turns
    .map((turn, index) => ({ turn, index }))
    .filter((entry) => typeof entry.turn.seq === 'number')
    .sort(
      (left, right) =>
        (left.turn.seq as number) - (right.turn.seq as number) ||
        (left.turn.role === 'user' ? 0 : 1) - (right.turn.role === 'user' ? 0 : 1) ||
        left.index - right.index
    )
    .map((entry) => entry.turn);
  if (!numbered.length) return turns as Turn[];
  let cursor = 0;
  let changed = false;
  const ordered = turns.map((turn, index) => {
    if (typeof turn.seq !== 'number') return turn;
    const next = numbered[cursor++];
    if (next !== turns[index]) changed = true;
    return next;
  });
  return changed ? ordered : (turns as Turn[]);
}

/**
 * Inserts a local optimistic user prompt above any trailing live assistant
 * scope that arrived before the prompt (scope-first SSE), otherwise appends.
 */
export function insertOptimisticUserTurn(previous: readonly Turn[], userTurn: Turn): Turn[] {
  const next = [...previous];
  let at = next.length;
  while (at > 0) {
    const tail = next[at - 1];
    if (tail.role === 'assistant' && tail.seq !== undefined && tail.status === 'streaming') at -= 1;
    else break;
  }
  next.splice(at, 0, userTurn);
  return orderTurns(next);
}

/** Visible text used to pair an optimistic prompt with its archived counterpart. */
function turnText(turn: Turn): string {
  return (turn.role === 'user' ? stripActiveContext(turn.content) : turn.content).trim();
}

/** True when a local optimistic row matches the archived/broadcast turn text. */
function sameLocalTurn(left: Turn, right: Turn): boolean {
  if (left.role !== right.role || typeof left.seq === 'number') return false;
  return turnText(left) === turnText(right);
}

/**
 * Finds the archived user prompt an incoming optimistic snapshot turn belongs
 * to. Main-window snapshots can still carry the unsequenced optimistic user row
 * while a detached window has already hydrated the archived user + assistant
 * pair; pairing by the following assistant seq prevents inserting a duplicate
 * user bubble at the bottom.
 */
function pairedArchivedPrompt(
  incoming: readonly Turn[],
  index: number,
  previous: readonly Turn[]
): Turn | null {
  const turn = incoming[index];
  if (!turn || turn.role !== 'user' || typeof turn.seq === 'number') return null;
  const nextAssistant = incoming.slice(index + 1).find(
    (entry) => entry.role === 'assistant' && typeof entry.seq === 'number'
  );
  if (!nextAssistant || typeof nextAssistant.seq !== 'number') return null;
  const assistantIndex = previous.findIndex(
    (entry) => entry.role === 'assistant' && entry.seq === nextAssistant.seq
  );
  if (assistantIndex < 0) return null;
  for (let cursor = assistantIndex - 1; cursor >= 0; cursor -= 1) {
    const candidate = previous[cursor];
    if (candidate.role !== 'user') continue;
    return typeof candidate.seq === 'number' && turnText(candidate) === turnText(turn)
      ? candidate
      : null;
  }
  return null;
}

/** Applies one incoming turn snapshot onto an existing turn without losing local ids. */
function mergeTurn(base: Turn, incoming: Turn): Turn {
  const next: Turn = { ...base };
  let changed = false;
  if (incoming.content && incoming.content !== base.content) {
    next.content = incoming.content;
    changed = true;
  }
  if (incoming.seq !== undefined && incoming.seq !== base.seq) {
    next.seq = incoming.seq;
    changed = true;
  }
  const archiveFinal = incoming.status && incoming.status !== 'streaming';
  const keepComplete = base.status && base.status !== 'streaming' && incoming.status === 'streaming';
  if (incoming.status && !keepComplete && incoming.status !== base.status) {
    next.status = incoming.status;
    changed = true;
  } else if (archiveFinal && incoming.status !== base.status) {
    next.status = incoming.status;
    changed = true;
  }
  const events = mergeTurnEvents(base.events, incoming.events);
  if (events && events !== base.events) {
    next.events = events;
    changed = true;
  }
  if (incoming.childScopes || base.childScopes) {
    const childScopes = { ...(base.childScopes ?? {}), ...(incoming.childScopes ?? {}) };
    if (JSON.stringify(childScopes) !== JSON.stringify(base.childScopes ?? {})) {
      next.childScopes = childScopes;
      changed = true;
    }
  }
  for (const key of ['context', 'mentions', 'model', 'usage', 'durationMs', 'origin', 'replyTo'] as const) {
    const value = incoming[key];
    if (value !== undefined && value !== base[key]) {
      (next as unknown as Record<string, unknown>)[key] = value;
      changed = true;
    }
  }
  if (incoming.actions?.length && incoming.actions !== base.actions) {
    next.actions = incoming.actions;
    changed = true;
  }
  if (incoming.viewport && !base.viewport) {
    next.viewport = true;
    changed = true;
  }
  return changed ? next : base;
}

/**
 * Reconciles hydrated or broadcast turns into the visible list. Archived human
 * rows reconcile with an optimistic local prompt, live-only turns survive, and
 * turns are inserted in seq order with fresh local ids.
 */
export function mergeTurnsByIdentity(
  previous: readonly Turn[],
  incoming: readonly Turn[],
  allocateId: () => number
): Turn[] {
  if (!incoming.length) return orderTurns(previous);
  const result = [...previous];
  const matched = new Set<Turn>();
  const paired = new Map<Turn, Turn>();
  incoming.forEach((turn, index) => {
    const counterpart = pairedArchivedPrompt(incoming, index, previous);
    if (counterpart) paired.set(turn, counterpart);
  });
  const ordered = [...incoming].sort((left, right) => {
    const leftSeq = typeof left.seq === 'number' ? left.seq : Number.MAX_SAFE_INTEGER;
    const rightSeq = typeof right.seq === 'number' ? right.seq : Number.MAX_SAFE_INTEGER;
    return leftSeq - rightSeq;
  });
  for (const turn of ordered) {
    const counterpart = paired.get(turn);
    if (counterpart) {
      const current = result.find((entry) => entry.seq === counterpart.seq && entry.role === counterpart.role);
      if (current) {
        matched.add(current);
        const merged = mergeTurn(current, turn);
        if (merged !== current) result[result.indexOf(current)] = merged;
        continue;
      }
    }
    const existing = result.find(
      (entry) =>
        !matched.has(entry) &&
        ((typeof turn.seq === 'number' &&
          entry.role === turn.role &&
          entry.seq === turn.seq) ||
          sameLocalTurn(entry, turn))
    );
    if (existing) {
      matched.add(existing);
      const merged = mergeTurn(existing, turn);
      if (merged !== existing) result[result.indexOf(existing)] = merged;
      continue;
    }
    const addition: Turn = { ...turn, id: allocateId() };
    if (typeof addition.seq === 'number') {
      const at = result.findIndex(
        (entry) => typeof entry.seq === 'number' && entry.seq > (addition.seq as number)
      );
      if (at < 0) result.push(addition);
      else result.splice(at, 0, addition);
    } else {
      result.push(addition);
    }
  }
  return orderTurns(result);
}
