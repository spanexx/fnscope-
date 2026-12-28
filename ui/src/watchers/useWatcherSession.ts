/** Loads and polls the selected watcher's read-only transcript while the dialog is open. */
import { useCallback, useEffect, useRef, useState } from 'react';
import { fetchWatcherSession } from '../api';
import type { ScopeDescriptor } from '../types/index';
import type { WatcherSessionResponse } from './types';
import { watcherErrorMessage } from './workspace';

/** Owns one selected watcher session snapshot and its selection-change refresh rules. */
export function useWatcherSession({
  openDialog,
  scope,
  scopeId,
  selectedId,
  lastSessionId,
}: {
  openDialog: boolean;
  scope: ScopeDescriptor | null;
  scopeId: string | null;
  selectedId: string | null;
  lastSessionId: string;
}) {
  const [session, setSession] = useState<WatcherSessionResponse | null>(null);
  const [sessionLoading, setSessionLoading] = useState(false);
  const [sessionError, setSessionError] = useState<string | null>(null);
  const [sessionRefreshKey, setSessionRefreshKey] = useState(0);
  const loadedSessionForRef = useRef<string | null>(null);

  const resetSessionState = useCallback(() => {
    loadedSessionForRef.current = null;
    setSession(null);
    setSessionError(null);
    setSessionLoading(false);
    setSessionRefreshKey(0);
  }, []);

  const clearSessionState = useCallback(() => {
    loadedSessionForRef.current = null;
    setSession(null);
    setSessionError(null);
    setSessionLoading(false);
  }, []);

  const refreshSession = useCallback(() => {
    setSessionRefreshKey((key) => key + 1);
  }, []);

  const acceptSession = useCallback((next: WatcherSessionResponse) => {
    setSession(next);
    setSessionError(null);
  }, []);

  const rejectSession = useCallback((error: string) => {
    setSessionError(error);
  }, []);

  const retrySession = useCallback(() => {
    setSessionError(null);
    setSessionRefreshKey((key) => key + 1);
  }, []);

  // Transcript refreshes while a watcher is selected; selection changes clear
  // the old session first, while polls and run completions refresh silently.
  useEffect(() => {
    if (!openDialog || !scope || !selectedId) {
      loadedSessionForRef.current = null;
      setSession(null);
      setSessionError(null);
      setSessionLoading(false);
      return undefined;
    }
    const controller = new AbortController();
    const changed = loadedSessionForRef.current !== selectedId;
    loadedSessionForRef.current = selectedId;
    if (changed) {
      setSession(null);
      setSessionError(null);
      setSessionLoading(true);
    }
    const load = () =>
      fetchWatcherSession(scope, selectedId, controller.signal)
        .then((next) => {
          if (controller.signal.aborted) return;
          setSession(next);
          setSessionError(null);
          setSessionLoading(false);
        })
        .catch((caught: unknown) => {
          if (controller.signal.aborted) return;
          setSessionError(watcherErrorMessage(caught));
          setSessionLoading(false);
        });
    void load();
    const timer = window.setInterval(() => {
      if (controller.signal.aborted) return;
      fetchWatcherSession(scope, selectedId, controller.signal)
        .then((next) => {
          if (controller.signal.aborted) return;
          setSession(next);
          setSessionError(null);
        })
        .catch(() => undefined);
    }, 1500);
    return () => {
      controller.abort();
      window.clearInterval(timer);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [openDialog, scopeId, selectedId, lastSessionId, sessionRefreshKey]);

  return {
    session,
    sessionLoading,
    sessionError,
    resetSessionState,
    clearSessionState,
    refreshSession,
    acceptSession,
    rejectSession,
    retrySession,
  };
}
