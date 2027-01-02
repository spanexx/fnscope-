import { useEffect, useRef, type Dispatch, type SetStateAction } from 'react';
import { listTerminalSessions } from '../api';
import { getUiState, setUiState, type TerminalTab } from '../state/uiState';
import type { TerminalSessionView } from '../types/index';
import { matchingUserShell, mergeTerminalSessions, planFirstTerminalOpen } from './tabs';

/** How often an open terminal dock refreshes its shared session list. */
export const TERMINAL_SESSION_POLL_MS = 1500;

export interface TerminalSessionSyncOptions {
  open: boolean;
  tab: TerminalTab;
  sessionId: string | null;
  /** Active project scope; undefined while workspace boot has not chosen one. */
  scopeId: string | null | undefined;
  sessions: TerminalSessionView[];
  setSessions: Dispatch<SetStateAction<TerminalSessionView[]>>;
  setNotice: (notice: string | null) => void;
  setLoading: (loading: boolean) => void;
  createShell: () => Promise<TerminalSessionView | null>;
}

/**
 * Keeps the terminal dock synced with the server-owned PTY registry: lists once
 * on open, creates the first user shell when empty, reconciles a missing saved
 * id once, and merges new agent sessions while the dock stays open without
 * stealing the selected tab or xterm focus.
 */
export function useTerminalSessions({
  open,
  tab,
  sessionId,
  scopeId,
  sessions,
  setSessions,
  setNotice,
  setLoading,
  createShell,
}: TerminalSessionSyncOptions): void {
  const opened = useRef(false);
  const appliedScope = useRef<string | null | undefined>(undefined);
  const scopeIdRef = useRef(scopeId);
  scopeIdRef.current = scopeId;
  const scopeReady = scopeId !== undefined;
  const missingLookup = useRef<{
    id: string;
    status: 'pending' | 'checked' | 'failed';
  } | null>(null);

  useEffect(() => {
    if (!open) {
      opened.current = false;
      appliedScope.current = undefined;
      return;
    }
    if (!scopeReady) return;
    if (opened.current) return;
    opened.current = true;
    let cancelled = false;
    setLoading(true);
    setNotice(null);
    void listTerminalSessions()
      .then(async (incoming) => {
        if (cancelled) return;
        setSessions(incoming);
        const activeScope = scopeIdRef.current;
        appliedScope.current = activeScope;
        const plan = planFirstTerminalOpen(
          incoming,
          getUiState().terminalSessionId,
          activeScope
        );
        if (plan.kind === 'keep') {
          // A selected live session always owns the interactive PTY tab, even
          // when a stale saved state still points at the Cards runner.
          if (getUiState().terminalTab !== 'pty') setUiState({ terminalTab: 'pty' });
          return;
        }
        if (plan.kind === 'select') {
          // A known tab exists, but a requested id that is not in this snapshot
          // may be newer than the list (Show Terminal after an agent run). Keep
          // it; the missing-session effect re-lists once before any fallback.
          const saved = getUiState().terminalSessionId?.trim() ?? '';
          if (saved) {
            if (getUiState().terminalTab !== 'pty') setUiState({ terminalTab: 'pty' });
            return;
          }
          setUiState({ terminalTab: 'pty', terminalSessionId: plan.sessionId });
          return;
        }
        await createShell();
      })
      .catch((error: unknown) => {
        if (cancelled) return;
        const message = error instanceof Error ? error.message : String(error);
        setNotice(`Terminal sessions unavailable: ${message}`);
        setUiState({ terminalTab: 'cards' });
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
      // A cancelled first list must be retried when the scope becomes ready.
      if (appliedScope.current === undefined) opened.current = false;
    };
  }, [open, scopeReady, createShell, setLoading, setNotice, setSessions]);

  // Switching projects keeps old tabs alive but selects (or starts) a user
  // shell rooted in the newly active scope instead of reusing another repo's.
  useEffect(() => {
    if (!open || !scopeReady) return;
    if (appliedScope.current === undefined) return;
    if (appliedScope.current === scopeId) return;
    appliedScope.current = scopeId;
    const scoped = matchingUserShell(sessions, scopeId);
    if (scoped) {
      setUiState({ terminalTab: 'pty', terminalSessionId: scoped.id });
      return;
    }
    void createShell();
  }, [open, scopeReady, scopeId, sessions, createShell]);

  // A requested session can be newer than this list (an assistant run creates
  // one while the panel is open). Re-list once and merge instead of replacing
  // the requested id with the first tab; only fall back when the server says it is gone.
  useEffect(() => {
    if (!open || tab !== 'pty') return;
    const wanted = sessionId?.trim() ?? '';
    if (!wanted) {
      missingLookup.current = null;
      if (sessions.length > 0) setUiState({ terminalSessionId: sessions[0].id });
      return;
    }
    if (sessions.some((session) => session.id === wanted)) {
      missingLookup.current = null;
      return;
    }
    const lookup = missingLookup.current;
    if (lookup?.id === wanted) {
      // Pending: one fetch is already in flight. Failed: keep the id for a retry
      // on the next open; the server never said this session is gone.
      if (lookup.status !== 'checked') return;
      const next = sessions[0]?.id ?? null;
      missingLookup.current = null;
      setUiState(
        next
          ? { terminalSessionId: next }
          : { terminalSessionId: null, terminalTab: 'cards' }
      );
      return;
    }
    missingLookup.current = { id: wanted, status: 'pending' };
    void listTerminalSessions()
      .then((incoming) => {
        setSessions((current) => mergeTerminalSessions(current, incoming));
        if (missingLookup.current?.id === wanted) {
          missingLookup.current = { id: wanted, status: 'checked' };
        }
      })
      .catch(() => {
        if (missingLookup.current?.id === wanted) {
          missingLookup.current = { id: wanted, status: 'failed' };
        }
      });
  }, [open, tab, sessionId, sessions, setSessions]);

  // Agent runs create sessions while the dock is open; a quiet reconcile poll
  // adds new tabs, refreshes status dots and drops sessions the server reaped
  // without changing the user's selection while it is still live.
  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    const timer = window.setInterval(() => {
      void listTerminalSessions()
        .then((incoming) => {
          if (!cancelled) {
            setSessions((current) => mergeTerminalSessions(current, incoming));
          }
        })
        .catch(() => {
          // Keep the current tabs; the next poll or PtyTerminal stream recovers.
        });
    }, TERMINAL_SESSION_POLL_MS);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [open, setSessions]);
}
