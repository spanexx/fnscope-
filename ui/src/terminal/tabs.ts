import type { TerminalSessionView } from '../lib/types';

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

/**
 * Keeps a saved live session, otherwise selects the first server session, and
 * only creates a shell when the server has none. Pure so the fallback is tested.
 */
export function planFirstTerminalOpen(
  sessions: Pick<TerminalSessionView, 'id'>[],
  savedId: string | null
): FirstOpenPlan {
  const saved = savedId?.trim() ?? '';
  if (saved && sessions.some((session) => session.id === saved)) {
    return { kind: 'keep', sessionId: saved };
  }
  if (sessions.length > 0) {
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
