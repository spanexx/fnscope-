/** Durable assistant session hydration helpers kept outside the provider. */
import { fetchAssistantSession, fetchScopeEvents } from '../api';
import { hydrateConversation, pruneEmptyInterruptedTurns } from './session';
import type { AgentEventView, ScopeDescriptor } from '../types/index';
import type { SessionPendingInput } from '../types/index';
import type { Turn } from './AssistantProvider';

/** Fetches the events of every child scope referenced by a parent event list. */
export async function fetchChildScopes(
  scope: ScopeDescriptor,
  events: AgentEventView[],
  signal?: AbortSignal
): Promise<Record<string, AgentEventView[]>> {
  const ids = [
    ...new Set(
      events
        .map((event) =>
          typeof event.payload?.childScopeId === 'string' ? event.payload.childScopeId : ''
        )
        .filter((id) => id.length > 0)
    ),
  ];
  const out: Record<string, AgentEventView[]> = {};
  await Promise.all(
    ids.map(async (id) => {
      try {
        const child = await fetchScopeEvents(scope, id, signal);
        out[id] = child.events;
      } catch {
        // A child scope is additive; losing it must not hide the parent.
      }
    })
  );
  return out;
}

/** One hydrated session together with the durable events of its scopes. */
export interface HydratedScopeSession {
  sessionId: string;
  turns: Turn[];
  pending: SessionPendingInput[];
  nextId: number;
}

/**
 * Loads the durable conversation archive plus every archived scope's events.
 * Shared by initial hydration, missed-SSE discovery and post-cancel recovery.
 */
export async function fetchHydratedSession(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<HydratedScopeSession> {
  const session = await fetchAssistantSession(scope, signal);
  const hydrated = hydrateConversation(session, true);
  const archived = hydrated.turns.filter(
    (turn) => turn.role === 'assistant' && typeof turn.seq === 'number'
  );
  const entries = await Promise.all(
    archived.map(async (turn) => {
      const seq = turn.seq as number;
      try {
        const events = await fetchScopeEvents(scope, `s${seq}`, signal);
        const childScopes = await fetchChildScopes(scope, events.events, signal);
        return [seq, events.events, childScopes] as const;
      } catch {
        return null;
      }
    })
  );
  const bySeq = new Map<
    number,
    readonly [number, AgentEventView[], Record<string, AgentEventView[]>]
  >();
  for (const entry of entries) {
    if (entry) bySeq.set(entry[0], entry);
  }
  const turns = pruneEmptyInterruptedTurns(
    hydrated.turns.map((turn) => {
      if (turn.role !== 'assistant' || typeof turn.seq !== 'number') return turn;
      const entry = bySeq.get(turn.seq);
      if (!entry) return turn;
      return {
        ...turn,
        events: Array.isArray(entry[1]) ? entry[1] : [],
        ...(Object.keys(entry[2]).length ? { childScopes: entry[2] } : {}),
      };
    })
  );
  return {
    sessionId: session.session.id,
    turns,
    pending: session.pending ?? [],
    nextId: hydrated.nextId,
  };
}
