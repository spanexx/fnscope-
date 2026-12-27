import { useCallback, useEffect, useRef, useState, type FormEvent } from 'react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import {
  AlertCircle,
  Clock3,
  Eye,
  Loader2,
  Pause,
  Play,
  Plus,
  RefreshCw,
  RotateCcw,
  Send,
  ShieldAlert,
  X,
} from 'lucide-react';
import Button from '../components/Button';
import Badge from '../components/Badge';
import IconButton from '../components/IconButton';
import {
  controlScopeWatcherCountdown,
  fetchScopeFindings,
  fetchScopeWatchers,
  fetchWatcherProfiles,
  fetchWatcherSession,
  postAssistantActivity,
  resetScopeWatcher,
  runScopeWatcher,
  sendWatcherChat,
  setScopeWatcherEnabled,
} from '../api';
import { useAssistant } from '../assistant/AssistantProvider';
import {
  canStageWatcherRun,
  countdownClock,
  parseWatcherVerdictMessage,
  stagedWatcherPrompt,
  watcherCountdownPercent,
  watcherDisplayFindings,
  watcherMessageStatusLabel,
  watcherMessageStatusTone,
  watcherModeLabel,
  watcherOriginId,
  watcherOriginLabel,
  watcherRunNotice,
  watcherStickerTargetId,
  watcherStopLabel,
  watcherStopTone,
  watcherVerdictLabel,
  watcherVerdictTone,
} from '../assistant/watcher';
import { formatGeneratedAt } from '../lib/graph';
import { broadcastWorkspaceMessage } from '../lib/panelSync';
import type {
  AssistantArchiveMessage,
  ScopeDescriptor,
  ScopeFinding,
  WatcherCountdownAction,
  WatcherFinding,
  WatcherProfileView,
  WatcherRunResponse,
  WatcherScopeView,
  WatcherSessionResponse,
} from '../lib/types';
import { useFocusTrap } from '../state/useFocusTrap';
import WatcherProfileEditor from './WatcherProfileEditor';
import { AI_TEXTAREA, StatusBanners } from './settingsUi';

interface WatchersDialogProps {
  open: boolean;
  /** Active project; watcher state and findings are scoped to it. */
  scope: ScopeDescriptor | null;
  /** Optional profile to select when opening from a specific sticker or link. */
  initialWatcherId?: string | null;
  onClose: () => void;
  /** Reveals the assistant panel after staging a prompt or taking over. */
  onOpenAssistant?: () => void;
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/**
 * Watcher workspace: profile list, live countdown controls, finding summary,
 * read-only transcript and direct human chat in the watcher's own session.
 */
export default function WatchersDialog({
  open,
  scope,
  initialWatcherId = null,
  onClose,
  onOpenAssistant,
}: WatchersDialogProps) {
  const dialogRef = useRef<HTMLElement>(null);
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
  const [session, setSession] = useState<WatcherSessionResponse | null>(null);
  const [sessionLoading, setSessionLoading] = useState(false);
  const [sessionError, setSessionError] = useState<string | null>(null);
  const [sessionRefreshKey, setSessionRefreshKey] = useState(0);
  const [runs, setRuns] = useState<Record<string, WatcherRunResponse>>({});
  const [chatDraft, setChatDraft] = useState('');
  const loadedSessionForRef = useRef<string | null>(null);
  const chatTypingPingAt = useRef(0);

  const scopeId = scope?.id ?? null;
  const compatibility = scope?.compatibility === true;
  const openDialog = open && Boolean(scope) && !compatibility;

  const requestClose = useCallback(() => {
    if (busy === null) onClose();
  }, [busy, onClose]);

  useFocusTrap(dialogRef, openDialog, requestClose, {
    initialFocus: true,
    restoreFocus: true,
  });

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
    setSession(null);
    setSessionError(null);
    setSessionLoading(false);
    setSessionRefreshKey(0);
    setRuns({});
    setChatDraft('');
    loadedSessionForRef.current = null;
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
        const preferred = (initialWatcherId ?? '').trim();
        const target = watcherStickerTargetId(rows);
        const chosen =
          (preferred && profileList.some((profile) => profile.id === preferred)
            ? preferred
            : null) ??
          (target && profileList.some((profile) => profile.id === target) ? target : null) ??
          profileList[0]?.id ??
          null;
        setSelectedId(chosen);
      })
      .catch((caught: unknown) => {
        if (!cancelled) setError(errorMessage(caught));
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

  const selectedRow = selectedId
    ? scopeRows.find((row) => row.profile.id === selectedId) ?? null
    : null;
  const selectedProfile = creating
    ? null
    : selectedId
      ? profiles.find((profile) => profile.id === selectedId) ?? selectedRow?.profile ?? null
      : null;
  const lastSessionId = selectedRow?.lastSessionId ?? '';
  const openSessionId = session?.agentSession?.id ?? '';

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
          setSessionError(errorMessage(caught));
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
      setSession(null);
      setSessionError(null);
      loadedSessionForRef.current = null;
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
      setSessionRefreshKey((key) => key + 1);
      window.dispatchEvent(new Event('fnscope:watcher-run'));
    } catch (caught) {
      setError(errorMessage(caught));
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
      setError(errorMessage(caught));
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
      setSession(null);
      setSessionError(null);
      await refreshProjectState();
      setSessionRefreshKey((key) => key + 1);
      setNotice(`Session reset for ${profile.name}.`);
    } catch (caught) {
      setError(errorMessage(caught));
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
      setError(errorMessage(caught));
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
      setSession(response);
      setSessionError(null);
      await refreshProjectState();
      setSessionRefreshKey((key) => key + 1);
      window.dispatchEvent(new Event('fnscope:watcher-run'));
      setNotice(`Sent message to ${selectedProfile?.name ?? 'watcher'}.`);
    } catch (caught) {
      setError(errorMessage(caught));
      setSessionRefreshKey((key) => key + 1);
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

  function retrySession() {
    setSessionError(null);
    setSessionRefreshKey((key) => key + 1);
  }

  function renderMessage(message: AssistantArchiveMessage, watcherName: string) {
    const originLabel = watcherOriginLabel(message.origin, { [selectedId ?? '']: watcherName });
    const human = message.role === 'user' && !message.origin;
    const automaticWatcherAssistant =
      message.role === 'assistant' && watcherOriginId(message.origin) !== null;
    const verdictCard = automaticWatcherAssistant
      ? parseWatcherVerdictMessage(message.content)
      : null;
    const stageable =
      verdictCard !== null &&
      selectedProfile?.mode !== 'audit_only' &&
      canStageWatcherRun({
        ok: true,
        verdict: verdictCard.verdict,
        rationale: verdictCard.rationale,
        nextPrompt: verdictCard.nextPrompt || undefined,
        findings: verdictCard.findings,
      });
    return (
      <li
        key={message.id || `${message.seq}`}
        data-watcher-message={message.seq}
        data-message-role={message.role}
        data-message-status={message.status}
        className={`rounded-lg border p-3 ${
          human ? 'border-accent/30 bg-accent/[0.04]' : 'border-line/80 bg-bg/40'
        }`}
      >
        <div className="flex min-w-0 flex-wrap items-center gap-1.5">
          <Badge tone={human ? 'accent' : message.origin ? 'info' : 'neutral'}>
            {human ? 'Human' : message.role === 'assistant' ? 'Assistant' : 'Watcher turn'}
          </Badge>
          {originLabel ? (
            <Badge tone="info" title={message.origin}>
              {originLabel}
            </Badge>
          ) : null}
          <Badge tone={watcherMessageStatusTone(message.status)}>
            {watcherMessageStatusLabel(message.status)}
          </Badge>
          <span className="ml-auto flex min-w-0 items-center gap-2 font-mono text-[10px] text-faint">
            {message.createdAt ? (
              <time dateTime={message.createdAt} title={message.createdAt}>
                {formatGeneratedAt(message.createdAt)}
              </time>
            ) : null}
            <span className="shrink-0">{message.ref || `m${message.seq}`}</span>
          </span>
        </div>
        <div className="mt-2 min-w-0 break-words">
          {verdictCard ? (
            <div
              data-watcher-verdict-card={verdictCard.verdict}
              className="min-w-0 rounded-md border border-line/70 bg-bg/50 p-2.5"
            >
              <div className="flex min-w-0 flex-wrap items-center gap-1.5">
                <Badge tone={watcherVerdictTone(verdictCard.verdict)}>
                  {watcherVerdictLabel(verdictCard.verdict)}
                </Badge>
              </div>
              {verdictCard.rationale ? (
                <p className="mt-1.5 break-words text-[12px] leading-5 text-muted">
                  {verdictCard.rationale}
                </p>
              ) : null}
              {verdictCard.nextPrompt ? (
                <div
                  data-watcher-verdict-next-prompt
                  className="mt-2 rounded-md border border-line/60 bg-surface/60 px-2.5 py-2"
                >
                  <div className="flex min-w-0 flex-wrap items-center gap-2">
                    <span className="font-mono text-[10px] uppercase tracking-[0.08em] text-faint">
                      Next prompt
                    </span>
                    {stageable ? (
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        className="ml-auto"
                        disabled={busy !== null}
                        title="Fill the composer with the staged prompt; nothing is sent"
                        onClick={() => stagePrompt(verdictCard.nextPrompt)}
                      >
                        Stage in composer
                      </Button>
                    ) : null}
                  </div>
                  <p className="mt-1 whitespace-pre-wrap break-words text-[12px] leading-5 text-ink">
                    {verdictCard.nextPrompt}
                  </p>
                </div>
              ) : null}
              {verdictCard.findings.length ? (
                <ul className="mt-2 space-y-1" data-watcher-verdict-findings>
                  {verdictCard.findings.map((finding) => (
                    <li
                      key={finding.key}
                      className="flex min-w-0 items-start gap-2 rounded-md border border-line/70 bg-bg/40 px-2 py-1.5"
                    >
                      <Badge
                        tone={
                          finding.severity === 'error'
                            ? 'err'
                            : finding.severity === 'warn'
                              ? 'warn'
                              : 'accent'
                        }
                      >
                        {finding.severity}
                      </Badge>
                      <span className="min-w-0 break-words text-[12px] leading-5 text-muted">
                        <span className="font-medium text-ink">{finding.title}</span>
                        {finding.detail ? ` · ${finding.detail}` : ''}
                      </span>
                    </li>
                  ))}
                </ul>
              ) : null}
            </div>
          ) : automaticWatcherAssistant ? (
            <div data-watcher-verdict-fallback className="min-w-0 space-y-1.5">
              <Badge tone={watcherVerdictTone('halt')}>{watcherVerdictLabel('halt')}</Badge>
              <div className="assistant-markdown min-w-0">
                <ReactMarkdown remarkPlugins={[remarkGfm]}>{message.content}</ReactMarkdown>
              </div>
            </div>
          ) : message.role === 'assistant' ? (
            <div className="assistant-markdown min-w-0">
              <ReactMarkdown remarkPlugins={[remarkGfm]}>{message.content}</ReactMarkdown>
            </div>
          ) : (
            <p className="whitespace-pre-wrap text-[12.5px] leading-5 text-ink">
              {message.content}
            </p>
          )}
        </div>
      </li>
    );
  }

  function renderFindings(items: WatcherFinding[]) {
    if (!items.length) {
      return (
        <p className="rounded-md border border-line/70 bg-bg/40 px-3 py-2 text-[12px] text-muted">
          No open findings for this watcher.
        </p>
      );
    }
    return (
      <ul className="space-y-1.5" data-watcher-dialog-findings-list>
        {items.map((finding) => (
          <li
            key={finding.key}
            className="flex min-w-0 items-start gap-2 rounded-md border border-line/80 bg-bg/40 px-2.5 py-2"
          >
            <Badge
              tone={
                finding.severity === 'error'
                  ? 'err'
                  : finding.severity === 'warn'
                    ? 'warn'
                    : 'accent'
              }
            >
              {finding.severity}
            </Badge>
            <span className="min-w-0 break-words text-[12px] leading-5 text-muted">
              <span className="font-medium text-ink">{finding.title}</span>
              {finding.detail ? ` · ${finding.detail}` : ''}
            </span>
          </li>
        ))}
      </ul>
    );
  }

  if (!openDialog || !scope) return null;

  const run = selectedId ? runs[selectedId] : undefined;
  const storedFindings = selectedId
    ? findings.filter((finding) => finding.watcherId === selectedId)
    : [];
  const watcherFindings = watcherDisplayFindings(run, storedFindings);
  const transcript = session?.messages ?? [];
  const enabled = Boolean(selectedRow?.enabled);
  const activeCountdown = selectedRow?.countdown;
  const activeStop = selectedRow?.stop;
  const sessionTabActive = !creating && tab === 'session';
  const profileTabActive = creating || tab === 'profile';

  return (
    <div className="fixed inset-0 z-[75] grid place-items-center p-3 sm:p-6">
      <button
        type="button"
        className="absolute inset-0 bg-black/55 backdrop-blur-[1px]"
        aria-label="Dismiss Watchers"
        onClick={requestClose}
      />
      <section
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-label="Watchers"
        data-watcher-dialog
        data-watcher-selected={selectedId ?? ''}
        className="relative flex h-[min(88dvh,860px)] w-full max-w-[1120px] flex-col overflow-hidden rounded-xl border border-line-strong bg-surface shadow-2xl"
      >
        <header className="flex shrink-0 items-center justify-between gap-4 border-b border-line bg-bg px-4 py-3 sm:px-5">
          <div className="flex min-w-0 items-center gap-3">
            <span className="grid h-8 w-8 shrink-0 place-items-center rounded-lg border border-accent/30 bg-accent/10 text-accent">
              <Eye className="h-4 w-4" aria-hidden="true" />
            </span>
            <div className="flex min-w-0 items-baseline gap-2">
              <h3 className="shrink-0 text-[15px] font-semibold text-ink">Watchers</h3>
              <p className="min-w-0 truncate text-[12px] text-muted">{scope.label || scope.id}</p>
            </div>
          </div>
          <IconButton label="Close Watchers" size="sm" onClick={requestClose} disabled={busy !== null}>
            <X className="h-4 w-4" aria-hidden="true" />
          </IconButton>
        </header>

        <div className="flex min-h-0 flex-1 flex-col md:flex-row">
          <aside
            className="flex max-h-[35%] w-full shrink-0 flex-col border-b border-line bg-bg/40 md:max-h-none md:w-[270px] md:border-b-0 md:border-r"
            data-watcher-sidebar
          >
            <div className="flex shrink-0 items-center justify-between gap-2 border-b border-line/70 px-3 py-2.5">
              <div className="min-w-0">
                <h4 className="text-[12px] font-semibold uppercase tracking-[0.08em] text-muted">
                  Profiles
                </h4>
                <p className="mt-0.5 font-mono text-[10px] text-faint">
                  {profiles.length} saved
                </p>
              </div>
              <Button
                type="button"
                variant="secondary"
                size="sm"
                disabled={loading || busy !== null}
                onClick={startNew}
                data-watcher-new
              >
                <Plus className="h-3.5 w-3.5" aria-hidden="true" />
                New watcher
              </Button>
            </div>
            <div className="min-h-0 flex-1 overflow-y-auto p-2">
              {loading ? (
                <p className="flex items-center gap-2 px-2 py-3 text-[12px] text-muted">
                  <Loader2 className="h-3.5 w-3.5 animate-spin text-accent" aria-hidden="true" />
                  Reading watchers…
                </p>
              ) : profiles.length ? (
                <ul className="space-y-1">
                  {profiles.map((profile) => {
                    const row = scopeRows.find((entry) => entry.profile.id === profile.id);
                    const rowEnabled = row ? row.enabled : profile.enabled;
                    const active = !creating && selectedId === profile.id;
                    return (
                      <li key={profile.id}>
                        <button
                          type="button"
                          onClick={() => selectProfile(profile)}
                          disabled={busy !== null}
                          aria-current={active ? 'true' : undefined}
                          data-watcher-row={profile.id}
                          className={`flex w-full min-w-0 items-start gap-2 rounded-md px-2.5 py-2 text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:opacity-50 ${
                            active
                              ? 'bg-accent/10 text-ink'
                              : 'text-muted hover:bg-raised hover:text-ink'
                          }`}
                        >
                          <span
                            className={`mt-1.5 h-1.5 w-1.5 shrink-0 rounded-full ${
                              rowEnabled ? 'bg-ok' : 'bg-line-strong'
                            }`}
                            aria-hidden="true"
                          />
                          <span className="min-w-0 flex-1">
                            <span className="flex min-w-0 flex-wrap items-center gap-1.5">
                              <span className="truncate text-[12.5px] font-medium text-ink">
                                {profile.name}
                              </span>
                              <span className="rounded border border-line bg-raised px-1.5 py-px text-[10px] text-muted">
                                {watcherModeLabel(profile.mode)}
                              </span>
                            </span>
                            <span className="mt-0.5 block truncate text-[11px] text-muted">
                              {rowEnabled ? 'On' : 'Off'}
                              {row?.countdown
                                ? ` · ${countdownClock(row.countdown.remainingSeconds)}`
                                : row?.stop
                                  ? ` · ${watcherStopLabel(row.stop.reason)}`
                                  : row?.lastFinding
                                    ? ` · ${row.lastFinding}`
                                    : ''}
                            </span>
                          </span>
                          {row?.countdown?.state === 'running' ? (
                            <Clock3
                              className="mt-0.5 h-3 w-3 shrink-0 text-accent"
                              aria-hidden="true"
                            />
                          ) : row?.stop ? (
                            <ShieldAlert
                              className="mt-0.5 h-3 w-3 shrink-0 text-warn"
                              aria-hidden="true"
                            />
                          ) : null}
                        </button>
                      </li>
                    );
                  })}
                </ul>
              ) : (
                <div className="px-2 py-3 text-[12px] leading-5 text-muted">
                  No watcher profiles yet. Create one to audit this project without write
                  access.
                </div>
              )}
            </div>
          </aside>

          {selectedProfile || creating ? (
            <div className="flex min-h-0 min-w-0 flex-1 flex-col" data-watcher-detail>
              <div className="shrink-0 border-b border-line px-4 py-3">
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <div className="min-w-0">
                    <div className="flex min-w-0 flex-wrap items-center gap-2">
                      <h4 className="truncate text-[14px] font-semibold text-ink">
                        {creating ? 'New watcher' : selectedProfile?.name}
                      </h4>
                      {creating ? (
                        <Badge tone="accent">Draft</Badge>
                      ) : selectedProfile ? (
                        <>
                          <Badge tone={enabled ? 'ok' : 'neutral'}>
                            {enabled ? 'Enabled' : 'Off for project'}
                          </Badge>
                          <Badge tone="neutral">{watcherModeLabel(selectedProfile.mode)}</Badge>
                        </>
                      ) : null}
                    </div>
                    {creating ? (
                      <p className="mt-1 text-[11.5px] text-muted">
                        Save the profile before running or chatting with it.
                      </p>
                    ) : null}
                  </div>

                  {!creating && selectedProfile ? (
                    <div className="flex shrink-0 flex-wrap items-center gap-1.5">
                      <button
                        type="button"
                        role="switch"
                        aria-checked={enabled}
                        aria-label={`Enable ${selectedProfile.name} for this project`}
                        title={
                          selectedRow
                            ? 'Enabled for this project'
                            : 'Waiting for project watcher state'
                        }
                        disabled={busy !== null || !scope || compatibility || !selectedRow}
                        onClick={() => selectedRow && void toggleScopeWatcher(selectedRow)}
                        className={`relative mr-1 h-5 w-9 shrink-0 rounded-full border transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40 ${
                          enabled ? 'border-accent bg-accent' : 'border-line bg-raised'
                        }`}
                      >
                        <span
                          aria-hidden="true"
                          className={`absolute top-1/2 h-3.5 w-3.5 -translate-y-1/2 rounded-full transition-all ${
                            enabled ? 'left-[18px] bg-accent-ink' : 'left-0.5 bg-faint'
                          }`}
                        />
                      </button>
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        disabled={busy !== null}
                        title="Run a manual read-only check now"
                        onClick={() => void runCheck(selectedProfile)}
                      >
                        {busy === `run:${selectedProfile.id}` ? (
                          <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
                        ) : (
                          <Play className="h-3.5 w-3.5" aria-hidden="true" />
                        )}
                        Run check
                      </Button>
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        disabled={busy !== null || !selectedRow?.lastSessionId}
                        title={
                          selectedRow?.lastSessionId
                            ? 'Reset the mapped session; the next run starts fresh'
                            : 'No session to reset yet'
                        }
                        aria-label={`Reset session for ${selectedProfile.name}`}
                        onClick={() => void resetSession(selectedProfile)}
                      >
                        {busy === `reset:${selectedProfile.id}` ? (
                          <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
                        ) : (
                          <RotateCcw className="h-3.5 w-3.5" aria-hidden="true" />
                        )}
                        Reset session
                      </Button>
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        disabled={!openSessionId}
                        title={
                          openSessionId
                            ? 'Open this watcher session in the assistant'
                            : 'Run or chat once to map an agent session'
                        }
                        onClick={openSessionInAssistant}
                      >
                        <Eye className="h-3.5 w-3.5" aria-hidden="true" />
                        Open in assistant
                      </Button>
                    </div>
                  ) : null}
                </div>

                {!creating && selectedProfile ? (
                  <div
                    role="tablist"
                    aria-label="Watcher views"
                    className="mt-3 flex items-center gap-1"
                  >
                    <button
                      type="button"
                      role="tab"
                      aria-selected={tab === 'session'}
                      data-watcher-tab="session"
                      onClick={() => setTab('session')}
                      className={`rounded-md px-2.5 py-1 text-[12px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                        tab === 'session'
                          ? 'bg-accent/15 text-ink'
                          : 'text-muted hover:bg-raised hover:text-ink'
                      }`}
                    >
                      Session
                    </button>
                    <button
                      type="button"
                      role="tab"
                      aria-selected={tab === 'profile'}
                      data-watcher-tab="profile"
                      onClick={() => setTab('profile')}
                      className={`rounded-md px-2.5 py-1 text-[12px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                        tab === 'profile'
                          ? 'bg-accent/15 text-ink'
                          : 'text-muted hover:bg-raised hover:text-ink'
                      }`}
                    >
                      Profile
                    </button>
                  </div>
                ) : null}
              </div>

              <div className="shrink-0 px-4 pt-3">
                <StatusBanners error={error} notice={notice} />
              </div>

              {!creating && selectedProfile ? (
                <div
                  hidden={tab !== 'session'}
                  role="tabpanel"
                  aria-label="Watcher session"
                  data-watcher-session-tab
                  className={`${sessionTabActive ? 'flex' : 'hidden'} min-h-0 min-w-0 flex-1 flex-col`}
                >
                  <div className="min-h-0 flex-1 space-y-3 overflow-y-auto p-4">
                    {activeCountdown ? (
                      <section
                        data-watcher-countdown={activeCountdown.watcherId}
                        data-countdown-state={activeCountdown.state}
                        className="rounded-lg border border-accent/35 bg-accent/[0.05] p-3"
                      >
                        <div className="flex min-w-0 flex-wrap items-center gap-2">
                          <Clock3 className="h-3.5 w-3.5 shrink-0 text-accent" aria-hidden="true" />
                          <span className="font-mono text-[13px] font-semibold text-accent">
                            {countdownClock(activeCountdown.remainingSeconds)}
                          </span>
                          <Badge tone={activeCountdown.state === 'paused' ? 'warn' : 'accent'}>
                            {activeCountdown.state === 'paused' ? 'Paused' : 'Auto-continue'}
                          </Badge>
                          <span className="min-w-0 flex-1 truncate text-[11.5px] text-muted" title={activeCountdown.prompt}>
                            {activeCountdown.prompt}
                          </span>
                        </div>
                        <div className="mt-2 h-1.5 overflow-hidden rounded-full bg-line/60">
                          <div
                            className="h-full rounded-full bg-accent transition-[width] duration-500"
                            style={{ width: `${watcherCountdownPercent(activeCountdown)}%` }}
                          />
                        </div>
                        <div className="mt-2 flex flex-wrap items-center gap-1.5">
                          <Button
                            type="button"
                            variant="secondary"
                            size="sm"
                            data-countdown-action={
                              activeCountdown.state === 'paused' ? 'resume' : 'pause'
                            }
                            disabled={busy !== null}
                            onClick={() =>
                              void controlCountdown(
                                activeCountdown.state === 'paused' ? 'resume' : 'pause'
                              )
                            }
                          >
                            {activeCountdown.state === 'paused' ? (
                              <Play className="h-3.5 w-3.5" aria-hidden="true" />
                            ) : (
                              <Pause className="h-3.5 w-3.5" aria-hidden="true" />
                            )}
                            {activeCountdown.state === 'paused' ? 'Resume' : 'Pause'}
                          </Button>
                          <Button
                            type="button"
                            variant="secondary"
                            size="sm"
                            data-countdown-action="cancel"
                            disabled={busy !== null}
                            onClick={() => void controlCountdown('cancel')}
                          >
                            <X className="h-3.5 w-3.5" aria-hidden="true" />
                            Cancel
                          </Button>
                          <Button
                            type="button"
                            variant="secondary"
                            size="sm"
                            data-countdown-action="take_over"
                            disabled={busy !== null}
                            title="Stop the countdown and put the prompt in the composer"
                            onClick={() => void controlCountdown('take_over')}
                          >
                            Take over
                          </Button>
                        </div>
                      </section>
                    ) : null}

                    {activeStop ? (
                      <div
                        data-watcher-stop={activeStop.reason}
                        role="status"
                        className="flex min-w-0 items-start gap-2 rounded-lg border border-warn/35 bg-warn/10 px-3 py-2 text-[12px] leading-5"
                      >
                        <Badge tone={watcherStopTone(activeStop.reason)}>
                          {watcherStopLabel(activeStop.reason)}
                        </Badge>
                        <span className="min-w-0 break-words text-muted">{activeStop.message}</span>
                      </div>
                    ) : null}

                    {run ? (
                      <section
                        data-watcher-last-run
                        className="rounded-lg border border-line bg-bg/40 p-3"
                      >
                        <div className="flex min-w-0 flex-wrap items-center gap-2">
                          <Badge tone={watcherVerdictTone(run.verdict)}>
                            {watcherVerdictLabel(run.verdict)}
                          </Badge>
                          <span className="font-mono text-[10px] uppercase tracking-[0.08em] text-faint">
                            Last manual run
                          </span>
                          {canStageWatcherRun(run) ? (
                            <Button
                              type="button"
                              variant="secondary"
                              size="sm"
                              className="ml-auto"
                              disabled={busy !== null}
                              title="Fill the composer with the staged prompt; nothing is sent"
                              onClick={() => stagePrompt(stagedWatcherPrompt(run))}
                            >
                              Stage in composer
                            </Button>
                          ) : null}
                        </div>
                        {run.rationale.trim() ? (
                          <p className="mt-1.5 break-words text-[12px] leading-5 text-muted">
                            {run.rationale}
                          </p>
                        ) : null}
                      </section>
                    ) : null}

                    <section data-watcher-findings>
                      <div className="mb-1.5 flex items-center gap-2">
                        <h5 className="text-[12px] font-semibold uppercase tracking-[0.08em] text-muted">
                          Open findings
                        </h5>
                        <span className="font-mono text-[10px] text-faint">
                          {watcherFindings.length}
                        </span>
                      </div>
                      {renderFindings(watcherFindings)}
                    </section>

                    <section data-watcher-transcript>
                      <div className="mb-1.5 flex min-w-0 items-center gap-2">
                        <h5 className="text-[12px] font-semibold uppercase tracking-[0.08em] text-muted">
                          Transcript
                        </h5>
                        {session?.session ? (
                          <span
                            className="min-w-0 truncate font-mono text-[10px] text-faint"
                            title={`Session ${session.session.id}`}
                          >
                            {session.session.id}
                          </span>
                        ) : null}
                        {sessionError ? (
                          <button
                            type="button"
                            onClick={retrySession}
                            className="ml-auto inline-flex shrink-0 items-center gap-1 rounded px-1.5 py-0.5 text-[10.5px] font-medium text-warn hover:bg-warn/10 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                          >
                            <RefreshCw className="h-3 w-3" aria-hidden="true" />
                            Retry
                          </button>
                        ) : null}
                      </div>
                      {sessionError ? (
                        <div
                          role="alert"
                          className="mb-2 flex items-start gap-2 rounded-md border border-warn/35 bg-warn/10 px-3 py-2 text-[11.5px] leading-4 text-warn"
                        >
                          <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0" aria-hidden="true" />
                          <span className="min-w-0 break-words">{sessionError}</span>
                        </div>
                      ) : null}
                      {sessionLoading && !session ? (
                        <p className="flex items-center gap-2 rounded-md border border-line/70 bg-bg/40 px-3 py-3 text-[12px] text-muted">
                          <Loader2
                            className="h-3.5 w-3.5 animate-spin text-accent"
                            aria-hidden="true"
                          />
                          Reading transcript…
                        </p>
                      ) : transcript.length ? (
                        <ol className="space-y-2">
                          {transcript.map((message) =>
                            renderMessage(message, selectedProfile.name)
                          )}
                        </ol>
                      ) : (
                        <p className="rounded-md border border-line/70 bg-bg/40 px-3 py-3 text-[12px] leading-5 text-muted">
                          No archived turns yet. Run a check or send a message below.
                        </p>
                      )}
                    </section>
                  </div>

                  <form
                    onSubmit={(event) => void submitChat(event)}
                    className="shrink-0 border-t border-line bg-bg/60 p-3 sm:px-4"
                    data-watcher-chat
                  >
                    <label
                      htmlFor="watcher-chat-message"
                      className="block text-[12px] font-medium text-ink"
                    >
                      Direct chat
                    </label>
                    <div className="mt-1 flex items-end gap-2">
                      <textarea
                        id="watcher-chat-message"
                        className={`${AI_TEXTAREA} min-h-[56px] flex-1`}
                        rows={2}
                        value={chatDraft}
                        disabled={busy !== null}
                        onChange={(event) => {
                          setChatDraft(event.target.value);
                          pingWatcherTyping();
                        }}
                        placeholder="Ask this watcher about its last check…"
                      />
                      <Button
                        type="submit"
                        variant="primary"
                        size="sm"
                        disabled={busy !== null || !chatDraft.trim()}
                      >
                        {busy === `chat:${selectedProfile.id}` ? (
                          <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
                        ) : (
                          <Send className="h-3.5 w-3.5" aria-hidden="true" />
                        )}
                        Send
                      </Button>
                    </div>
                    <p className="mt-1 text-[11px] text-muted">
                      Human message in this watcher&apos;s own session; read-only and unstamped.
                    </p>
                  </form>
                </div>
              ) : null}

              <div
                hidden={!creating && tab !== 'profile'}
                role="tabpanel"
                aria-label="Watcher profile"
                data-watcher-profile-tab
                className={`${profileTabActive ? 'flex' : 'hidden'} min-h-0 min-w-0 flex-1 flex-col`}
              >
                <WatcherProfileEditor
                  key={selectedProfile?.id ?? 'new'}
                  assistantModel={aiSettings?.model ?? ''}
                  assistantThinking={aiSettings?.thinking ?? ''}
                  profile={creating ? null : selectedProfile}
                  busy={busy}
                  onBusyChange={setBusy}
                  onProfileSaved={handleProfileSaved}
                  onProfileDeleted={handleProfileDeleted}
                  onError={setError}
                  onNotice={setNotice}
                  onClearBanners={clearBanners}
                />
              </div>
            </div>
          ) : (
            <div
              className="flex min-h-0 min-w-0 flex-1 flex-col items-center justify-center gap-3 p-6 text-center"
              data-watcher-empty
            >
              <span className="grid h-10 w-10 place-items-center rounded-full border border-line bg-bg text-faint">
                <Eye className="h-4 w-4" aria-hidden="true" />
              </span>
              <div>
                <h4 className="text-[14px] font-semibold text-ink">No watcher selected</h4>
                <p className="mt-1 max-w-sm text-[12px] leading-5 text-muted">
                  Select a saved profile or create a read-only watcher for this project.
                </p>
              </div>
              <Button
                type="button"
                variant="primary"
                size="sm"
                disabled={loading || busy !== null}
                onClick={startNew}
              >
                <Plus className="h-3.5 w-3.5" aria-hidden="true" />
                New watcher
              </Button>
            </div>
          )}
        </div>
      </section>
    </div>
  );
}
