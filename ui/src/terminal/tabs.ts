import type { TerminalSessionView } from '../types/index';

/** The pinned surface that always exists, even when no PTY session is live. */
export const CARDS_TAB_KEY = 'cards';

/** DOM ids shared by the tab strip and the tabpanels it controls. */
export function tabDomId(key: string): string {
  return `terminal-tab-${key}`;
}

/** DOM id of the panel controlled by one tab. */
export function panelDomId(key: string): string {
  return `terminal-panel-${key}`;
}

/** What the first open should do with the sessions the server still knows. */
export type FirstOpenPlan =
  | { kind: 'keep'; sessionId: string }
  | { kind: 'select'; sessionId: string }
  | { kind: 'create' };

type TerminalOpenCandidate = Pick<TerminalSessionView, 'id'> &
  Partial<Pick<TerminalSessionView, 'owner' | 'scopeId'>>;

/** First user shell owned by one active scope, or null when none exists. */
export function matchingUserShell(
  sessions: TerminalOpenCandidate[],
  scopeId: string | null
): TerminalOpenCandidate | null {
  return (
    sessions.find(
      (session) => session.owner === 'user' && (session.scopeId ?? null) === scopeId
    ) ?? null
  );
}

/**
 * Keeps a saved live session, otherwise selects the first server session, and
 * only creates a shell when the server has none. With a scope, a user shell from
 * another project is never reused; the active scope gets its own root shell.
 */
export function planFirstTerminalOpen(
  sessions: TerminalOpenCandidate[],
  savedId: string | null,
  scopeId?: string | null
): FirstOpenPlan {
  const saved = savedId?.trim() ?? '';
  const savedSession = saved ? sessions.find((session) => session.id === saved) : undefined;
  if (scopeId === undefined) {
    if (savedSession) return { kind: 'keep', sessionId: saved! };
    if (sessions.length > 0) return { kind: 'select', sessionId: sessions[0].id };
    return { kind: 'create' };
  }
  if (
    savedSession &&
    (savedSession.owner !== 'user' || (savedSession.scopeId ?? null) === scopeId)
  ) {
    return { kind: 'keep', sessionId: saved! };
  }
  const scoped = matchingUserShell(sessions, scopeId);
  if (scoped) return { kind: 'select', sessionId: scoped.id };
  if (scopeId === null && sessions.length > 0) {
    return { kind: 'select', sessionId: sessions[0].id };
  }
  return { kind: 'create' };
}

/** Which tab index receives focus after one roving-tabindex navigation key. */
export function nextTabIndex(current: number, count: number, key: string): number | null {
  if (count <= 0) return null;
  if (key === 'Home') return 0;
  if (key === 'End') return count - 1;
  if (key === 'ArrowLeft') return (current - 1 + count) % count;
  if (key === 'ArrowRight') return (current + 1) % count;
  return null;
}

/**
 * Focus follows intent: only an unconsumed direct tab selection focuses xterm.
 * A programmatic `terminalSessionId` change (assistant Show Terminal) has no
 * request, so it can never steal the user's keyboard.
 */
export function shouldFocusActivation(
  active: boolean,
  requestSeq: number | null | undefined,
  consumedSeq: number | null
): boolean {
  if (!active || requestSeq === null || requestSeq === undefined) return false;
  return requestSeq !== consumedSeq;
}

/**
 * Reconciles the tab list with an authoritative server snapshot: server rows
 * win, new sessions are appended, and sessions the server reaped are dropped so
 * stale tabs cannot accumulate forever.
 */
export function mergeTerminalSessions(
  current: TerminalSessionView[],
  incoming: TerminalSessionView[]
): TerminalSessionView[] {
  const fresh = new Map(incoming.map((session) => [session.id, session]));
  const seen = new Set<string>();
  const merged: TerminalSessionView[] = [];
  for (const session of current) {
    const row = fresh.get(session.id);
    if (!row) continue;
    seen.add(session.id);
    merged.push(row);
  }
  for (const session of incoming) {
    if (seen.has(session.id)) continue;
    seen.add(session.id);
    merged.push(session);
  }
  return merged;
}
