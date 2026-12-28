/**
 * Stateful watcher workspace controller: project snapshot loading, live polls,
 * selection, profile mutations, countdown/chat actions and session refresh.
 * The dialog component owns only layout and focus-trap wiring.
 */
import { useCallback, useEffect, useRef, useState, type FormEvent } from 'react';
import {
  controlScopeWatcherCountdown,
  fetchScopeFindings,
  fetchScopeWatchers,
  fetchWatcherProfiles,
  postAssistantActivity,
  resetScopeWatcher,
  runScopeWatcher,
  sendWatcherChat,
  setScopeWatcherEnabled,
} from '../api';
import { useAssistant } from '../assistant/AssistantProvider';
import { broadcastWorkspaceMessage } from '../state/panelSync';
import type { ScopeDescriptor } from '../types/index';
import type {
  ScopeFinding,
  WatcherCountdownAction,
  WatcherProfileView,
  WatcherRunResponse,
  WatcherScopeView,
} from './types';
import { watcherRunNotice } from './rules';
import { useWatcherSession } from './useWatcherSession';
import { initialWatcherSelection, watcherErrorMessage } from './workspace';

export function useWatcherWorkspace({
  open,
  scope,
  initialWatcherId = null,
  onOpenAssistant,
}: {
  open: boolean;
  scope: ScopeDescriptor | null;
  initialWatcherId?: string | null;
  onOpenAssistant?: () => void;
}) {
  const { aiSettings, setQuestion } = useAssistant();
  const [profiles, setProfiles] = useState<WatcherProfileView[]>([]);
  const [scopeRows, setScopeRows] = useState<WatcherScopeView[]>([]);
  const [findings, setFindings] = useState<ScopeFinding[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  const [tab, setTab] = useState<'session' | 'profile'>('session');
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [runs, setRuns] = useState<Record<string, WatcherRunResponse>>({});
  const [chatDraft, setChatDraft] = useState('');
  const chatTypingPingAt = useRef(0);

  const scopeId = scope?.id ?? null;
  const compatibility = scope?.compatibility === true;
  const openDialog = open && Boolean(scope) && !compatibility;

  const selectedRow = selectedId
    ? scopeRows.find((row) => row.profile.id === selectedId) ?? null
    : null;
  const selectedProfile = creating
    ? null
    : selectedId
      ? profiles.find((profile) => profile.id === selectedId) ?? selectedRow?.profile ?? null
      : null;
  const lastSessionId = selectedRow?.lastSessionId ?? '';
  const {
    session,
    sessionLoading,
    sessionError,
    resetSessionState,
    clearSessionState,
    refreshSession,
    acceptSession,
    rejectSession,
    retrySession,
  } = useWatcherSession({
    openDialog,
    scope,
    scopeId,
    selectedId,
    lastSessionId,
  });
  const openSessionId = session?.agentSession?.id ?? '';

  const clearBanners = useCallback(() => {
    setError(null);
    setNotice(null);
  }, []);

  // One dialog open owns one project snapshot; selection prefers the opener id,
  // then the sticker target rule, then the first saved profile.
  useEffect(() => {
    if (!openDialog || !scope) return undefined;
    const controller = new AbortController();
    let cancelled = false;
    setLoading(true);
    setError(null);
    setNotice(null);
    setSelectedId(null);
    setCreating(false);
    setTab('session');
    setProfiles([]);
    setScopeRows([]);
    setFindings([]);
    resetSessionState();
    setRuns({});
    setChatDraft('');
    chatTypingPingAt.current = 0;

    const rowsPromise = fetchScopeWatchers(scope, controller.signal).catch(() => []);
    const findingsPromise = fetchScopeFindings(scope, undefined, controller.signal).catch(
      () => []
    );
    Promise.all([fetchWatcherProfiles(controller.signal), rowsPromise, findingsPromise])
      .then(([profileList, rows, findingList]) => {
        if (cancelled) return;
        setProfiles(profileList);
        setScopeRows(rows);
        setFindings(findingList);
        setSelectedId(initialWatcherSelection(profileList, rows, initialWatcherId));
      })
      .catch((caught: unknown) => {
        if (!cancelled) setError(watcherErrorMessage(caught));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
      controller.abort();
    };
    // The scope id is the project boundary; reopening reads a fresh snapshot.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [openDialog, scopeId, initialWatcherId]);

  // Live countdowns and stop notices change outside this dialog too.
  useEffect(() => {
    if (!openDialog || !scope) return undefined;
    const controller = new AbortController();
    const timer = window.setInterval(() => {
      fetchScopeWatchers(scope, controller.signal)
        .then((rows) => {
          if (!controller.signal.aborted) setScopeRows(rows);
        })
        .catch(() => undefined);
    }, 1000);
    return () => {
      controller.abort();
      window.clearInterval(timer);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [openDialog, scopeId]);

  const findingsKey = scopeRows
    .map((row) => `${row.profile.id}:${row.lastFinding ?? ''}:${row.lastSessionId ?? ''}`)
    .join('|');
  useEffect(() => {
    if (!openDialog || !scope) return undefined;
    if (!scopeRows.length) {
      setFindings([]);
      return undefined;
    }
    const controller = new AbortController();
    fetchScopeFindings(scope, undefined, controller.signal)
      .then((rows) => {
        if (!controller.signal.aborted) setFindings(rows);
      })
      .catch(() => undefined);
    return () => controller.abort();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [openDialog, scopeId, findingsKey]);

  async function refreshProjectState() {
    if (!scope || scope.compatibility) return;
    const [rows, nextFindings] = await Promise.all([
      fetchScopeWatchers(scope).catch(() => null),
      fetchScopeFindings(scope).catch(() => null),
    ]);
    if (rows) setScopeRows(rows);
    if (nextFindings) setFindings(nextFindings);
  }

  function selectProfile(profile: WatcherProfileView) {
    setCreating(false);
    setSelectedId(profile.id);
    clearBanners();
  }

  function startNew() {
    setCreating(true);
    setSelectedId(null);
    setTab('profile');
    setChatDraft('');
    clearBanners();
  }

  function handleProfileSaved(saved: WatcherProfileView, created: boolean) {
    setProfiles((previous) =>
      previous.some((profile) => profile.id === saved.id)
        ? previous.map((profile) => (profile.id === saved.id ? saved : profile))
        : [...previous, saved]
    );
    setSelectedId(saved.id);
    setCreating(false);
    setNotice(`${created ? 'Created' : 'Saved'} ${saved.name}.`);
    void refreshProjectState();
    window.dispatchEvent(new Event('fnscope:watcher-run'));
  }

  function handleProfileDeleted(profile: WatcherProfileView) {
    setProfiles((previous) => previous.filter((entry) => entry.id !== profile.id));
    setScopeRows((previous) => previous.filter((row) => row.profile.id !== profile.id));
    setRuns((previous) => {
      const next = { ...previous };
      delete next[profile.id];
      return next;
    });
    if (selectedId === profile.id) {
      setSelectedId(null);
      clearSessionState();
    }
    setNotice(`Deleted ${profile.name}.`);
    void refreshProjectState();
    window.dispatchEvent(new Event('fnscope:watcher-run'));
  }

  async function runCheck(profile: WatcherProfileView) {
    if (!scope || scope.compatibility || busy !== null) return;
    setBusy(`run:${profile.id}`);
    clearBanners();
    try {
      const run = await runScopeWatcher(scope, profile.id);
      setRuns((previous) => ({ ...previous, [profile.id]: run }));
      setNotice(watcherRunNotice(profile.name, run));
      await refreshProjectState();
      refreshSession();
      window.dispatchEvent(new Event('fnscope:watcher-run'));
    } catch (caught) {
      setError(watcherErrorMessage(caught));
    } finally {
      setBusy(null);
    }
  }

  async function toggleScopeWatcher(row: WatcherScopeView) {
    if (!scope || scope.compatibility || busy !== null) return;
    const profile = row.profile;
    setBusy(`scope:${profile.id}`);
    clearBanners();
    try {
      await setScopeWatcherEnabled(scope, profile.id, !row.enabled);
      await refreshProjectState();
      setNotice(
        row.enabled
          ? `${profile.name} disabled for this project.`
          : `${profile.name} enabled for this project.`
      );
    } catch (caught) {
      setError(watcherErrorMessage(caught));
    } finally {
      setBusy(null);
    }
  }

  async function resetSession(profile: WatcherProfileView) {
    if (!scope || scope.compatibility || busy !== null) return;
    if (
      !window.confirm(
        `Reset the session for "${profile.name}"? Its next run starts a fresh session.`
      )
    ) {
      return;
    }
    setBusy(`reset:${profile.id}`);
    clearBanners();
    try {
      await resetScopeWatcher(scope, profile.id);
      setRuns((previous) => {
        const next = { ...previous };
        delete next[profile.id];
        return next;
      });
      clearSessionState();
      await refreshProjectState();
      refreshSession();
      setNotice(`Session reset for ${profile.name}.`);
    } catch (caught) {
      setError(watcherErrorMessage(caught));
    } finally {
      setBusy(null);
    }
  }

  async function controlCountdown(action: WatcherCountdownAction) {
    if (!scope || scope.compatibility || !selectedId || busy !== null) return;
    const id = selectedId;
    setBusy(`countdown:${id}:${action}`);
    clearBanners();
    try {
      const result = await controlScopeWatcherCountdown(scope, id, action);
      await refreshProjectState();
      window.dispatchEvent(new Event('fnscope:watcher-run'));
      if (action === 'take_over' && result.prompt?.trim()) {
        setQuestion(result.prompt.trim());
        onOpenAssistant?.();
      }
    } catch (caught) {
      setError(watcherErrorMessage(caught));
    } finally {
      setBusy(null);
    }
  }

  async function submitChat(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!scope || scope.compatibility || !selectedId || busy !== null) return;
    const message = chatDraft.trim();
    if (!message) return;
    setBusy(`chat:${selectedId}`);
    clearBanners();
    try {
      const response = await sendWatcherChat(scope, selectedId, message);
      setChatDraft('');
      acceptSession(response);
      await refreshProjectState();
      refreshSession();
      window.dispatchEvent(new Event('fnscope:watcher-run'));
      setNotice(`Sent message to ${selectedProfile?.name ?? 'watcher'}.`);
    } catch (caught) {
      setError(watcherErrorMessage(caught));
      rejectSession(watcherErrorMessage(caught));
      refreshSession();
    } finally {
      setBusy(null);
    }
  }

  function stagePrompt(prompt: string) {
    const text = prompt.trim();
    if (!text) return;
    setQuestion(text);
    onOpenAssistant?.();
  }

  function openSessionInAssistant() {
    if (!openSessionId) return;
    window.dispatchEvent(
      new CustomEvent('fnscope:open-session', { detail: { sessionId: openSessionId } })
    );
    // Popped-out assistant windows live in another webview, so also carry the
    // target session across the workspace sync channel.
    broadcastWorkspaceMessage({ type: 'open-session', sessionId: openSessionId });
    onOpenAssistant?.();
  }

  /** Presence ping for dialog chat typing, throttled like the assistant composer. */
  function pingWatcherTyping() {
    if (!scope || scope.compatibility) return;
    const now = Date.now();
    if (now - chatTypingPingAt.current < 1500) return;
    chatTypingPingAt.current = now;
    void postAssistantActivity(scope, 'typing').catch(() => undefined);
  }

  return {
    aiSettings,
    profiles,
    scopeRows,
    findings,
    selectedId,
    creating,
    tab,
    setTab,
    loading,
    busy,
    setBusy,
    error,
    setError,
    notice,
    setNotice,
    session,
    sessionLoading,
    sessionError,
    runs,
    chatDraft,
    setChatDraft,
    selectedRow,
    selectedProfile,
    lastSessionId,
    openSessionId,
    compatibility,
    clearBanners,
    selectProfile,
    startNew,
    handleProfileSaved,
    handleProfileDeleted,
    runCheck,
    toggleScopeWatcher,
    resetSession,
    controlCountdown,
    submitChat,
    stagePrompt,
    openSessionInAssistant,
    pingWatcherTyping,
    retrySession,
  };
}
