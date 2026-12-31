import React, { useEffect, useMemo, useRef, useState } from 'react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import {
  ArrowDown,
  Camera,
  Check,
  ChevronLeft,
  Copy,
  KeyRound,
  Loader2,
  Lock,
  Mic,
  MicOff,
  Reply,
  Settings2,
  Sparkles,
  X,
} from 'lucide-react';
import { useToast } from '../components/Toast';
import OperatorMark from '../components/OperatorMark';
import AssistantComposer from './AssistantComposer';
import PendingQueue from './PendingQueue';
import AssistantHeader from './AssistantHeader';
import AssistantScopeStream from './AssistantStream';
import AssistantSideRail from './AssistantSideRail';
import BlueprintIssuesModal from './BlueprintIssuesModal';
import LiveStatusStrip from './LiveStatusStrip';
import { fetchChildScopes, useAssistant, type Turn } from './AssistantProvider';
import {
  fetchAgentSessionEvents,
  fetchAgentSessions,
  fetchAssistantEngine,
  fetchAssistantSession,
  fetchScopeEvents,
  fetchScopeTrace,
  fetchScopeWatchers,
  fetchWatcherSession,
  postAssistantActivity,
} from '../api';
import {
  executionScopeEventMeta,
  executionScopes,
  showsReplyBubble,
  type ExecutionScopeMeta,
} from './scopes';
import { pendingPermissions } from './agentEvents';
import {
  engineDisplayName,
  hydrateWatcherTurns,
  insertMessageRef,
  mergeArchiveForExport,
  shortenSessionId,
} from './session';
import { normalizeToolMode, TOOL_MODE_LABEL, toolModeBadge } from './toolMode';
import {
  sessionBreadcrumb,
  sessionIsReadOnly,
  sessionIsTerminal,
  sessionKindLabel,
  sessionSiblings,
  sessionStatusLabel,
  sessionWatcherId,
} from './sessionViewer';
import { replyMetaItems, replyMetaTitle } from './replyMeta';
import { orderTurns } from './turnMerge';
import { watcherOriginLabel } from '../watchers';
import {
  assistantHeaderLabel,
  blueprintScopeCounts,
  blueprintStripSummary,
} from './header';
import type {
  AgentEventView,
  AgentSessionView,
  AgentTraceEntry,
  AssistantEngineInfo,
  DraftFnRecord,
  ToolMode,
} from '../types/index';
import type { AssistantMention } from './askContext';
import { assistantContextBadge, assistantContextTitle, hasContextDisclosure } from './context';
import { composerContextLabel, latestArchivedSeq, replySnippet } from './composer';
import {
  buildSessionExport,
  exportSessionFilename,
  renderSessionMarkdown,
} from './exportSession';
import { scrollElementIntoViewInList, scrollLockState } from './scroll';
import { PendingQuestionsPanel, SuspendedTurnsCard, WaitStrip } from './OrchestratorCards';
import { useAssistantClickAway } from './useAssistantClickAway';
export interface AssistantPanelProps {
  /** Whether the persistent right dock is visible. */
  open: boolean;
  /** Closes the dock. */
  onClose: () => void;
  /** Contextual mention from a function, input, caller or step. */
  mention?: AssistantMention | null;
  /** Opens the shared browser AI setup dialog, optionally on a specific tab. */
  onOpenSettings?: (tab?: 'model' | 'provider') => void;
  /** Assistant seq the HUD asked to reveal; the drawer scrolls and flashes it. */
  highlightSeq?: number | null;
  /** Float the assistant over the canvas. */
  onFloat?: () => void;
  /** Open the assistant in a native window (Tauri only). */
  onPopOut?: () => void;
  canPopOut?: boolean;
  /** Inline stickers rendered inside floating and pop-out panels. */
  stickers?: React.ReactNode;
  /** Current panel mode; controls the Dock action copy in the pill popover. */
  panelMode?: 'docked' | 'floating' | 'window';
  /** Docks a floating panel back into the workspace. */
  onDock?: () => void;
  /** Opens the watcher workspace from the wide side-rail cards. */
  onOpenWatchers?: (watcherId?: string | null) => void;
  /** Sends an in-flight turn to the background without stopping it (Ctrl+B). */
  onMoveToBackground?: () => void;
  /** Project drafts for the Blueprint State rail card and step counts. */
  drafts?: DraftFnRecord[];
}
const MAX_INCLUDED = 3;
/** Container width at which the assistant switches to the side-rail layout. */
const RAIL_BREAKPOINT = 900;
/**
 * The assistant drawer/window: one calm action stream inside FN Scope's warm
 * graphite palette. It never holds a second copy of the project: the shared
 * provider owns conversation, blueprints, inspection and tool-mode state.
 */
export default function AssistantPanel({
  open,
  onClose,
  mention,
  onOpenSettings,
  highlightSeq = null,
  onFloat,
  onPopOut,
  canPopOut = false,
  stickers,
  panelMode = 'docked',
  onDock,
  onOpenWatchers,
  onMoveToBackground,
  drafts = [],
}: AssistantPanelProps) {
  const { push } = useToast();
  const {
    scope,
    fn,
    neighbours,
    configured,
    agentRuntime,
    aiSettings,
    sessionId,
    turns,
    question,
    setQuestion,
    mode,
    setMode,
    access,
    setAccess,
    replyPermission,
    mentions,
    addMention,
    removeMention,
    include,
    toggleNeighbour,
    busy,
    error,
    vision,
    attachViewport,
    setAttachViewport,
    voicePlugin,
    listening,
    toggleVoice,
    inspection,
    inspecting,
    fixingIssues,
    annotatingIssues,
    inspectionError,
    dismissedIssues,
    runInspection,
    fixInspectionIssues,
    annotateInspectionIssues,
    dismissIssue,
    saveToolMode,
    ask,
    stop,
    clearWorkingFocus,
    showTerminal,
    agentFocus,
    clearAgentFocus,
    replyTo,
    setReplyTo,
  } = useAssistant();
  const rootRef = useRef<HTMLElement>(null); useAssistantClickAway(open, onClose);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const wasListening = useRef(false);
  const highlightedRef = useRef<number | null>(null);
  const stickToBottom = useRef(true);
  const lastUserCount = useRef(0);
  const lastPendingKey = useRef('');
  const copiedTimer = useRef<number | null>(null);
  const settleTimer = useRef<number | null>(null);
  const [flashedSeq, setFlashedSeq] = useState<number | null>(null);
  const [copiedId, setCopiedId] = useState<number | null>(null);
  const [nowMs, setNowMs] = useState(() => Date.now());
  const [engineInfo, setEngineInfo] = useState<AssistantEngineInfo | null>(null);
  const [logOpen, setLogOpen] = useState(false);
  const [traceEntries, setTraceEntries] = useState<AgentTraceEntry[]>([]);
  const [traceLoading, setTraceLoading] = useState(false);
  const [traceError, setTraceError] = useState<string | null>(null);
  const [copiedSession, setCopiedSession] = useState(false);
  const [sessions, setSessions] = useState<AgentSessionView[]>([]);
  const [sessionsOpen, setSessionsOpen] = useState(false);
  const [viewingSessionId, setViewingSessionId] = useState<string | null>(null);
  const [sessionEvents, setSessionEvents] = useState<AgentEventView[]>([]);
  const [sessionTurns, setSessionTurns] = useState<Turn[]>([]);
  const [sessionEventsLoading, setSessionEventsLoading] = useState(false);
  const [sessionEventsError, setSessionEventsError] = useState<string | null>(null);
  const [sessionRefreshKey, setSessionRefreshKey] = useState(0);
  const [watcherNames, setWatcherNames] = useState<Record<string, string>>({});
  const [inspectorOpen, setInspectorOpen] = useState(false);
  const [savingToolMode, setSavingToolMode] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [panelWidth, setPanelWidth] = useState(0);
  const [showJump, setShowJump] = useState(false); const [jumpAlert, setJumpAlert] = useState(false);
  const activityPingAt = useRef(0);
  const viewingSession = viewingSessionId
    ? sessions.find((row) => row.id === viewingSessionId)
    : undefined;
  const modeBadge = toolModeBadge(aiSettings?.toolMode);
  const effectiveToolMode = normalizeToolMode(aiSettings?.toolMode);
  const wide = panelWidth >= RAIL_BREAKPOINT;
  const headerLabel = useMemo(
    () => assistantHeaderLabel(fn?.name, scope?.label ?? scope?.id),
    [fn?.name, scope?.label, scope?.id]
  );
  const counts = useMemo(
    () => blueprintScopeCounts(fn ?? null, drafts),
    [fn, drafts]
  );
  const strip = useMemo(
    () =>
      blueprintStripSummary({
        inspection,
        inspecting,
        error: inspectionError,
        steps: counts.steps,
        callers: counts.callers,
      }),
    [inspection, inspecting, inspectionError, counts.steps, counts.callers]
  );

  const pendingApprovals = useMemo(() => {
    const out: Array<{
      scopeId: string;
      callId: string;
      action: string;
      preview: string;
      resources?: string[];
    }> = [];
    for (const turn of turns) {
      if (turn.role !== 'assistant' || typeof turn.seq !== 'number') continue;
      for (const entry of pendingPermissions(turn.events)) {
        out.push({ scopeId: `s${turn.seq}`, ...entry });
      }
    }
    return out;
  }, [turns]);
  const pendingKey = pendingApprovals
    .map((entry) => `${entry.scopeId}:${entry.callId}`)
    .join('|');

  // Measure the panel container so detached/wide panels switch to the side rail.
  useEffect(() => {
    if (!open) return undefined;
    const node = rootRef.current;
    if (!node || typeof ResizeObserver === 'undefined') return undefined;
    const measure = () => setPanelWidth(node.getBoundingClientRect().width);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => observer.disconnect();
  }, [open, scope?.id]);

  useEffect(() => {
    const timer = window.setInterval(() => setNowMs(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, []);

  // Ctrl+B moves an in-flight turn to the background without stopping it.
  useEffect(() => {
    if (!open || !onMoveToBackground) return undefined;
    const onKeyDown = (event: KeyboardEvent) => {
      if (!(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey) return;
      if (event.key.toLowerCase() !== 'b') return;
      event.preventDefault();
      onMoveToBackground();
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [open, onMoveToBackground]);

  const scopeId = scope?.id ?? null;
  useEffect(() => {
    if (!scope || scope.compatibility) {
      setEngineInfo(null);
      return undefined;
    }
    let cancelled = false;
    fetchAssistantEngine(scope)
      .then((info) => {
        if (!cancelled) setEngineInfo(info);
      })
      .catch(() => {
        // Older servers have no engine route; the header still shows the runtime id.
      });
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scopeId, sessionId, turns.length, busy]);

  useEffect(() => {
    setViewingSessionId(null);
    setSessionsOpen(false);
    setInspectorOpen(false);
  }, [scopeId]);

  useEffect(() => {
    if (!open) {
      setViewingSessionId(null);
      setSessionsOpen(false);
      setInspectorOpen(false);
    }
  }, [open]);

  // The session tree is drawer state: reload it on open and on every project
  // switch, without clearing a session selected by the watcher workspace.
  useEffect(() => {
    if (!open || !scope || scope.compatibility) {
      setSessions([]);
      return undefined;
    }
    const controller = new AbortController();
    fetchAgentSessions(scope, controller.signal)
      .then((rows) => {
        if (!controller.signal.aborted) setSessions(rows);
      })
      .catch(() => {
        // Older servers have no session route; the drawer simply lists none.
        if (!controller.signal.aborted) setSessions([]);
      });
    return () => controller.abort();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, scopeId]);

  // Watcher workspace hand-off: refresh the tree, collapse the strip, then
  // select the mapped agent session. Active even while the drawer is closed.
  useEffect(() => {
    if (!scope || scope.compatibility) return undefined;
    const onOpenSession = (event: Event) => {
      const detail = (event as CustomEvent<{ sessionId?: unknown }>).detail;
      const sessionId = typeof detail?.sessionId === 'string' ? detail.sessionId.trim() : '';
      if (!sessionId) return;
      fetchAgentSessions(scope)
        .then((rows) => {
          setSessions(rows);
          setSessionsOpen(false);
          if (rows.some((row) => row.id === sessionId)) setViewingSessionId(sessionId);
        })
        .catch(() => {
          setSessionsOpen(false);
          setViewingSessionId(sessionId);
        });
    };
    window.addEventListener('fnscope:open-session', onOpenSession);
    return () => window.removeEventListener('fnscope:open-session', onOpenSession);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scopeId, scope?.compatibility]);

  useEffect(() => {
    if (!open || !scope || scope.compatibility) return undefined;
    const refreshSessions = () => {
      fetchAgentSessions(scope)
        .then((rows) => {
          setSessions(rows);
          setSessionRefreshKey((key) => key + 1);
        })
        .catch(() => undefined);
    };
    window.addEventListener('fnscope:watcher-run', refreshSessions);
    return () => window.removeEventListener('fnscope:watcher-run', refreshSessions);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, scopeId]);

  // A selected session reads through the same event projection as a turn scope;
  // watcher sessions load their complete archived transcript plus each turn trace.
  useEffect(() => {
    if (!open || !scope || scope.compatibility || !viewingSessionId) {
      setSessionEvents([]);
      setSessionTurns([]);
      setSessionEventsError(null);
      setSessionEventsLoading(false);
      return undefined;
    }
    const controller = new AbortController();
    const watcherId = sessionWatcherId(viewingSession);
    setSessionEventsLoading(true);
    setSessionEventsError(null);
    if (watcherId) {
      setSessionEvents([]);
      setSessionTurns([]);
      const sessionId = viewingSessionId;
      fetchWatcherSession(scope, watcherId, controller.signal)
        .then(async (payload) => {
          const turns = hydrateWatcherTurns(payload).map((turn, index) => ({
            ...turn,
            id: -(index + 1),
          }));
          const archived = turns.filter(
            (turn) => turn.role === 'assistant' && typeof turn.seq === 'number'
          );
          const entries = await Promise.all(
            archived.map(async (turn) => {
              const seq = turn.seq as number;
              try {
                const events = await fetchAgentSessionEvents(
                  scope,
                  sessionId,
                  controller.signal,
                  { scopeId: `s${seq}` }
                );
                return [seq, events.events] as const;
              } catch {
                // A missing per-turn trace must not hide the archived transcript.
                return null;
              }
            })
          );
          if (controller.signal.aborted) return;
          const bySeq = new Map<number, AgentEventView[]>();
          for (const entry of entries) {
            if (entry) bySeq.set(entry[0], entry[1]);
          }
          setSessionTurns(
            turns.map((turn) => {
              if (turn.role !== 'assistant' || typeof turn.seq !== 'number') return turn;
              const events = bySeq.get(turn.seq);
              return events ? { ...turn, events } : turn;
            })
          );
        })
        .catch((caught: unknown) => {
          if (controller.signal.aborted) return;
          setSessionTurns([]);
          setSessionEventsError(caught instanceof Error ? caught.message : String(caught));
        })
        .finally(() => {
          if (!controller.signal.aborted) setSessionEventsLoading(false);
        });
    } else {
      setSessionTurns([]);
      fetchAgentSessionEvents(scope, viewingSessionId, controller.signal)
        .then((response) => {
          if (!controller.signal.aborted) setSessionEvents(response.events);
        })
        .catch((caught: unknown) => {
          if (controller.signal.aborted) return;
          setSessionEvents([]);
          setSessionEventsError(caught instanceof Error ? caught.message : String(caught));
        })
        .finally(() => {
          if (!controller.signal.aborted) setSessionEventsLoading(false);
        });
    }
    return () => controller.abort();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [
    open,
    scopeId,
    viewingSessionId,
    viewingSession?.sessionKind,
    viewingSession?.ownerKey,
    sessionRefreshKey,
  ]);

  // Watcher names only feed origin badges in the thread; the rail owns actions.
  useEffect(() => {
    if (!open || !scope || scope.compatibility) {
      setWatcherNames({});
      return undefined;
    }
    const controller = new AbortController();
    fetchScopeWatchers(scope, controller.signal)
      .then((rows) => {
        if (controller.signal.aborted) return;
        const names: Record<string, string> = {};
        for (const row of rows) names[row.profile.id] = row.profile.name;
        setWatcherNames(names);
      })
      .catch(() => {
        if (!controller.signal.aborted) setWatcherNames({});
      });
    return () => controller.abort();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, scopeId, turns.length]);

  /** Reports human composer activity so presence-aware countdowns pause. */
  const pingWatcherActivity = (kind: 'typing' | 'focus' | 'send' | 'edit') => {
    if (!scope || scope.compatibility) return;
    const now = Date.now();
    if (kind === 'typing' && now - activityPingAt.current < 1500) return;
    activityPingAt.current = now;
    void postAssistantActivity(scope, kind).catch(() => {
      // Presence ping is best-effort; the countdown still fires on schedule.
    });
  };

  const externalSessionId = engineInfo?.session?.externalSessionId ?? null;
  const engineName =
    engineInfo?.engine?.name ??
    engineDisplayName(engineInfo?.engineId ?? agentRuntime ?? undefined);
  const engineVersion = engineInfo?.engine?.version ?? '';
  const engineAvailable =
    engineInfo?.engine !== undefined && engineInfo?.engine !== null
      ? engineInfo.engine.available
      : configured !== false;

  /** Header session rows: always include a main orchestrator row. */
  const headerSessions = useMemo<AgentSessionView[]>(() => {
    const rows = [...sessions];
    if (!rows.some((row) => row.sessionKind === 'main')) {
      rows.unshift({
        id: `main:${scope?.id ?? 'scope'}`,
        projectScopeId: scope?.id ?? '',
        sessionKind: 'main',
        parentSessionId: null,
        parentActionId: null,
        ownerKey: null,
        engineId: String(engineInfo?.engineId ?? agentRuntime ?? 'builtin'),
        externalSessionId,
        eventScopeId: 's1',
        label: headerLabel.full,
        interactionMode: 'interactive',
        model: aiSettings?.model ?? null,
        thinking: aiSettings?.thinking ?? null,
        status: busy ? 'running' : 'idle',
        createdAt: '',
        updatedAt: '',
      });
    }
    return rows;
  }, [
    sessions,
    scope?.id,
    engineInfo?.engineId,
    agentRuntime,
    externalSessionId,
    headerLabel.full,
    aiSettings?.model,
    aiSettings?.thinking,
    busy,
  ]);

  const copySessionId = async () => {
    if (!externalSessionId) return;
    try {
      await navigator.clipboard.writeText(externalSessionId);
      setCopiedSession(true);
      window.setTimeout(() => setCopiedSession(false), 1500);
    } catch {
      // Clipboard failures leave the full id visible for manual copy.
    }
  };

  const openSessionLog = async () => {
    setLogOpen(true);
    setTraceLoading(true);
    setTraceError(null);
    try {
      const seqs = turns
        .filter((turn) => turn.role === 'assistant' && typeof turn.seq === 'number')
        .map((turn) => turn.seq as number);
      const latest = seqs.length ? Math.max(...seqs) : null;
      if (latest !== null && scope) {
        setTraceEntries(await fetchScopeTrace(scope, `s${latest}`));
      } else {
        setTraceEntries([]);
      }
    } catch (caught) {
      setTraceError(caught instanceof Error ? caught.message : String(caught));
      setTraceEntries([]);
    } finally {
      setTraceLoading(false);
    }
  };

  /** Keeps the newest row visible after layout and markdown hydration. */
  const scrollToBottom = React.useCallback((smooth = false) => {
    const list = listRef.current;
    if (!list) return;
    const apply = () => {
      if (!listRef.current) return;
      if (smooth) list.scrollTo({ top: list.scrollHeight, behavior: 'smooth' });
      else list.scrollTop = list.scrollHeight;
    };
    apply();
    window.requestAnimationFrame(apply);
    window.requestAnimationFrame(() => window.requestAnimationFrame(apply));
  }, []);

  useEffect(
    () => () => {
      if (copiedTimer.current) window.clearTimeout(copiedTimer.current);
      if (settleTimer.current) window.clearTimeout(settleTimer.current);
    },
    []
  );

  // Streaming text and markdown reflow grow the inner thread without changing
  // the scroll container's own box; follow content growth while pinned to bottom.
  useEffect(() => {
    if (!open) return undefined;
    const content = contentRef.current;
    if (!content || typeof ResizeObserver === 'undefined') return undefined;
    const observer = new ResizeObserver(() => {
      if (stickToBottom.current) scrollToBottom();
    });
    observer.observe(content);
    return () => observer.disconnect();
  }, [open, scope?.id, scrollToBottom]);

  // A live thought has its own max-height scroller; keep its newest line visible.
  useEffect(() => {
    if (!open) return;
    const list = listRef.current;
    if (!list) return;
    list
      .querySelectorAll<HTMLElement>('[data-thought-scroll="working"]')
      .forEach((node) => {
        node.scrollTop = node.scrollHeight;
      });
  }, [open, turns, busy]);

  // Opening the drawer, refreshing or switching projects always starts at the
  // newest turn, including when hydration lands after the first paint.
  useEffect(() => {
    if (!open) return undefined;
    stickToBottom.current = true; setShowJump(false); setJumpAlert(false);
    scrollToBottom();
    const timer = window.setTimeout(() => {
      if (stickToBottom.current) scrollToBottom();
    }, 140);
    return () => window.clearTimeout(timer);
  }, [open, scope?.id, scrollToBottom]);

  useEffect(() => {
    if (!open) return;
    const frame = window.requestAnimationFrame(() => inputRef.current?.focus());
    return () => window.cancelAnimationFrame(frame);
  }, [open]);

  useEffect(() => {
    if (!open || !mention) return;
    addMention(mention);
    const frame = window.requestAnimationFrame(() => inputRef.current?.focus());
    return () => window.cancelAnimationFrame(frame);
  }, [open, mention?.seq, addMention]);

  useEffect(() => {
    if (wasListening.current && !listening && open) {
      const frame = window.requestAnimationFrame(() => inputRef.current?.focus());
      wasListening.current = listening;
      return () => window.cancelAnimationFrame(frame);
    }
    wasListening.current = listening;
    return undefined;
  }, [listening, open]);

  useEffect(() => {
    const list = listRef.current;
    if (!list) return;
    const userCount = turns.filter((turn) => turn.role === 'user').length;
    if (userCount !== lastUserCount.current) {
      if (userCount > lastUserCount.current) stickToBottom.current = true;
      lastUserCount.current = userCount;
    }
    if (pendingKey !== lastPendingKey.current) {
      if (pendingKey) stickToBottom.current = true;
      lastPendingKey.current = pendingKey;
    }
    if (!stickToBottom.current) { if (busy) setJumpAlert(true); return; }
    scrollToBottom();
    if (settleTimer.current) window.clearTimeout(settleTimer.current);
    settleTimer.current = window.setTimeout(() => {
      if (stickToBottom.current) scrollToBottom();
    }, 90);
  }, [turns, busy, pendingKey, scrollToBottom]);

  useEffect(() => {
    if (!open || highlightSeq == null) {
      highlightedRef.current = null;
      return;
    }
    if (highlightedRef.current === highlightSeq) return;
    const node = listRef.current?.querySelector<HTMLElement>(
      `[data-seq="${highlightSeq}"]`
    );
    if (!node) return;
    highlightedRef.current = highlightSeq;
    stickToBottom.current = false;
    setShowJump(true);
    scrollElementIntoViewInList(listRef.current, node);
    setFlashedSeq(highlightSeq);
    const timer = window.setTimeout(() => {
      setFlashedSeq((current) => (current === highlightSeq ? null : current));
    }, 1800);
    return () => window.clearTimeout(timer);
  }, [open, highlightSeq, turns]);

  const lastQuestion = [...turns].reverse().find((turn) => turn.role === 'user')?.content;
  const orderedTurns = useMemo(() => orderTurns(turns), [turns]);
  const scopes = useMemo(() => executionScopes(orderedTurns), [orderedTurns]);
  const watcherScopes = useMemo(() => executionScopes(sessionTurns), [sessionTurns]);
  const nonMainSessions = sessions.filter((row) => row.sessionKind !== 'main');
  const sessionSiblingRows = viewingSession ? sessionSiblings(sessions, viewingSession.id) : [];
  const composerLabel = composerContextLabel(fn);
  const latestSeq = latestArchivedSeq(turns);

  const handleListScroll = () => {
    const list = listRef.current; if (!list) return;
    const next = scrollLockState(list, busy);
    stickToBottom.current = next.locked; setShowJump(next.showJump); setJumpAlert(next.alert);
  };

  const jumpToBottom = () => {
    stickToBottom.current = true; setShowJump(false); setJumpAlert(false); scrollToBottom(true);
  };

  /** Opens the Blueprint Issues modal and loads an inspection when needed. */
  const openInspector = () => {
    setInspectorOpen(true);
    if (!inspection || inspectionError) void runInspection();
  };

  const changeToolMode = async (next: ToolMode) => {
    if (next === effectiveToolMode || savingToolMode) return;
    setSavingToolMode(true);
    try {
      await saveToolMode(next);
      push(`Tool mode set to ${TOOL_MODE_LABEL[next]}`, 'success');
    } catch (caught) {
      push(caught instanceof Error ? caught.message : String(caught), 'error');
    } finally {
      setSavingToolMode(false);
    }
  };

  const copyMessage = async (turn: Turn) => {
    const copy = async (text: string) => {
      try {
        await navigator.clipboard.writeText(text);
      } catch {
        const area = document.createElement('textarea');
        area.value = text;
        area.style.position = 'fixed';
        area.style.opacity = '0';
        document.body.appendChild(area);
        area.select();
        document.execCommand('copy');
        area.remove();
      }
    };
    await copy(turn.content);
    setCopiedId(turn.id);
    if (copiedTimer.current) window.clearTimeout(copiedTimer.current);
    copiedTimer.current = window.setTimeout(() => setCopiedId(null), 1400);
  };

  /** Downloads the current session with archive ids and resolved tool calls. */
  const exportSession = async (format: 'md' | 'json') => {
    if (!scope || turns.length === 0 || exporting) return;
    setExporting(true);
    try {
      const focus = fn
        ? { id: fn.id, name: fn.name, filePath: fn.filePath }
        : agentFocus
          ? {
              id: agentFocus.id,
              name: agentFocus.name,
              filePath: agentFocus.file ?? '',
            }
          : null;
      let exportTurns = turns;
      const traces: Record<string, Awaited<ReturnType<typeof fetchScopeTrace>>> = {};
      if (!scope.compatibility) {
        try {
          const archive = await fetchAssistantSession(scope);
          exportTurns = mergeArchiveForExport(archive, turns);
        } catch {
          // Export the local conversation if the archive refetch fails.
        }
        exportTurns = await Promise.all(
          exportTurns.map(async (turn) => {
            if (turn.role !== 'assistant' || typeof turn.seq !== 'number') return turn;
            const scopeId = `s${turn.seq}`;
            try {
              const [events, trace] = await Promise.all([
                fetchScopeEvents(scope, scopeId),
                fetchScopeTrace(scope, scopeId).catch(() => []),
              ]);
              const childScopes = await fetchChildScopes(scope, events.events);
              if (trace.length) traces[scopeId] = trace;
              return {
                ...turn,
                events: events.events,
                ...(Object.keys(childScopes).length ? { childScopes } : {}),
              };
            } catch {
              return turn;
            }
          })
        );
      }
      const payload = buildSessionExport({
        sessionId,
        scope,
        turns: exportTurns,
        mode,
        access,
        focus,
        traces,
        runtime: {
          agent: agentRuntime,
          engineName,
          engineSessionId: externalSessionId,
          ...(aiSettings?.toolMode ? { toolMode: aiSettings.toolMode } : {}),
        },
      });
      const text =
        format === 'json'
          ? JSON.stringify(payload, null, 2)
          : renderSessionMarkdown(payload);
      const type =
        format === 'json'
          ? 'application/json;charset=utf-8'
          : 'text/markdown;charset=utf-8';
      const blob = new Blob([text], { type });
      const url = URL.createObjectURL(blob);
      const anchor = document.createElement('a');
      anchor.href = url;
      const filename = exportSessionFilename(payload, format);
      anchor.download = filename;
      document.body.appendChild(anchor);
      anchor.click();
      anchor.remove();
      // WebView2 can start the save asynchronously; revoking immediately cancels it.
      window.setTimeout(() => URL.revokeObjectURL(url), 3000);
      push(`Exported ${filename}`, 'success');
    } catch (caught) {
      push(caught instanceof Error ? caught.message : String(caught), 'error');
    } finally {
      setExporting(false);
    }
  };

  /** Reply targets one archived message; the provider persists the reference. */
  const startReply = (turn: Turn) => {
    if (typeof turn.seq !== 'number') return;
    setReplyTo({ seq: turn.seq, content: turn.content });
    window.requestAnimationFrame(() => inputRef.current?.focus());
  };

  const renderMessageActions = (turn: Turn) => {
    const ref = typeof turn.seq === 'number' ? `#m${turn.seq}` : 'this message';
    const metaItems = turn.role === 'assistant' ? replyMetaItems(turn) : [];
    return (
      <div className="mt-1 flex items-center gap-1">
        <button
          type="button"
          data-message-action="copy"
          aria-label={`Copy ${ref}`}
          onClick={() => void copyMessage(turn)}
          className="inline-flex items-center gap-1 rounded border border-transparent px-1 py-0.5 text-[11px] text-faint transition-colors hover:border-line hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
        >
          {copiedId === turn.id ? (
            <Check className="h-2.5 w-2.5 text-ok" aria-hidden="true" />
          ) : (
            <Copy className="h-2.5 w-2.5" aria-hidden="true" />
          )}
          {copiedId === turn.id ? 'Copied' : 'Copy'}
        </button>
        {typeof turn.seq === 'number' ? (
          <button
            type="button"
            data-message-action="reply"
            aria-label={`Reply to ${ref}`}
            onClick={() => startReply(turn)}
            className="inline-flex items-center gap-1 rounded border border-transparent px-1 py-0.5 text-[11px] text-faint transition-colors hover:border-line hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            <Reply className="h-2.5 w-2.5" aria-hidden="true" />
            Reply
          </button>
        ) : null}
        {metaItems.length ? (
          <span
            data-reply-meta
            title={replyMetaTitle(turn)}
            className="ml-1 hidden min-w-0 items-center truncate font-mono text-[10px] text-faint group-hover:inline-flex group-focus-within:inline-flex"
          >
            {metaItems.join(' \u00b7 ')}
          </span>
        ) : null}
      </div>
    );
  };

  const renderSeqRef = (turn: Turn) => {
    if (typeof turn.seq !== 'number') return null;
    const seq = turn.seq;
    return (
      <button
        type="button"
        onClick={() => {
          setQuestion(insertMessageRef(question, seq));
          window.requestAnimationFrame(() => inputRef.current?.focus());
        }}
        aria-label={`Insert @m${seq} in the question`}
        title={`Insert @m${seq} in the question`}
        className="inline-flex shrink-0 items-center rounded border border-line bg-surface/70 px-1 py-0.5 font-mono text-[11px] leading-4 text-faint transition-colors hover:border-accent/40 hover:text-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
      >
        #m{seq}
      </button>
    );
  };

  /** One transcript turn, shared by the orchestrator thread and session viewer. */
  const renderTurn = (turn: Turn, scopeMeta: ExecutionScopeMeta | undefined) => {
    if (turn.role === 'user') {
      return (
        <div
          key={turn.id}
          data-seq={typeof turn.seq === 'number' ? turn.seq : undefined}
          className={`ml-auto min-w-0 max-w-[85%] rounded-xl border border-line bg-raised/70 px-3 py-2 text-[14px] leading-[1.55] text-ink [overflow-wrap:anywhere]${
            flashedSeq === turn.seq ? ' ring-2 ring-accent/60' : ''
          }`}
        >
          {watcherOriginLabel(turn.origin, watcherNames) ? (
            <div className="mb-1">
              <span
                data-watcher-origin={turn.origin}
                className="inline-flex items-center gap-1 rounded border border-accent/30 bg-accent/10 px-1.5 py-0.5 font-mono text-[9.5px] font-medium uppercase tracking-[0.08em] text-accent"
              >
                {watcherOriginLabel(turn.origin, watcherNames)}
              </span>
            </div>
          ) : (
            <span className="sr-only">You asked</span>
          )}
          {turn.replyTo ? (
            <p
              data-reply-ref={turn.replyTo.seq}
              className="mb-1 min-w-0 break-words rounded border border-line bg-surface/60 px-1.5 py-0.5 font-mono text-[11px] text-faint"
            >
              {'\u21b3'} Replying to #m{turn.replyTo.seq}
              {turn.replyTo.snippet ? ` \u00b7 ${turn.replyTo.snippet}` : ''}
            </p>
          ) : null}
          <div className="flex min-w-0 items-start gap-2">
            <p className="min-w-0 flex-1 whitespace-pre-wrap break-words [overflow-wrap:anywhere]">
              {turn.content}
            </p>
            {typeof turn.seq === 'number' ? (
              <span className="shrink-0 pt-0.5">{renderSeqRef(turn)}</span>
            ) : null}
          </div>
          {turn.mentions?.length ? (
            <div className="mt-1 flex flex-wrap gap-1">
              {turn.mentions.map((entry) => (
                <span
                  key={`${entry.id}-${entry.seq}`}
                  className="rounded border border-line bg-surface/60 px-1.5 py-0.5 font-mono text-[10px] text-muted"
                >
                  {entry.label}
                </span>
              ))}
            </div>
          ) : null}
          {turn.viewport ? (
            <span className="mt-1 inline-flex items-center gap-1 rounded border border-line bg-surface/60 px-1.5 py-0.5 font-mono text-[10px] text-muted">
              <Camera className="h-2.5 w-2.5" aria-hidden="true" />
              Viewport attached
            </span>
          ) : null}
          {renderMessageActions(turn)}
        </div>
      );
    }
    const hasReply = showsReplyBubble(turn.content);
    return (
      <React.Fragment key={turn.id}>
        {scopeMeta ? (
          <AssistantScopeStream
            turn={turn}
            meta={scopeMeta}
            nowMs={nowMs}
            onReplyPermission={replyPermission}
            onShowTerminal={showTerminal}
            projectScopeId={scope?.id}
          />
        ) : null}
        {hasReply ? (
          <div
            data-seq={typeof turn.seq === 'number' ? turn.seq : undefined}
            className={`group mr-2 min-w-0 py-1${flashedSeq === turn.seq ? ' ring-2 ring-accent/60' : ''}`}
          >
            <div className="mb-1 flex min-w-0 items-center gap-1.5">
              <OperatorMark size={12} className="shrink-0 text-accent" />
              {watcherOriginLabel(turn.origin, watcherNames) ? (
                <span
                  data-watcher-origin={turn.origin}
                  className="min-w-0 truncate rounded border border-accent/30 bg-accent/10 px-1.5 py-0.5 font-mono text-[9.5px] font-medium uppercase tracking-[0.08em] text-accent"
                  title={watcherOriginLabel(turn.origin, watcherNames) ?? undefined}
                >
                  {watcherOriginLabel(turn.origin, watcherNames)}
                </span>
              ) : null}
              <span className="ml-auto flex shrink-0 items-center gap-1.5">
                {renderSeqRef(turn)}
                {turn.context && hasContextDisclosure(turn.context) ? (
                  <span
                    className="inline-flex shrink-0 items-center rounded border border-line bg-panel px-1 py-0.5 font-mono text-[11px] text-faint"
                    title={assistantContextTitle(turn.context)}
                  >
                    {assistantContextBadge(turn.context)}
                  </span>
                ) : null}
              </span>
            </div>
            <div className="assistant-markdown min-w-0 break-words">
              <ReactMarkdown remarkPlugins={[remarkGfm]}>{turn.content}</ReactMarkdown>
            </div>
            {turn.status !== 'streaming' ? renderMessageActions(turn) : null}
          </div>
        ) : null}
      </React.Fragment>
    );
  };

  if (!open || !scope) return null;

  const mainBody = (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col">
      <div
        data-assistant-sticker-bar
        className={`assistant-sticker-bar items-center gap-1 border-b border-line/60 px-3 py-1 ${
          wide ? 'hidden' : 'flex shrink-0'
        }`}
      >
        {stickers}
      </div>

      {sessionsOpen && nonMainSessions.length ? (
        <div className="flex shrink-0 flex-wrap items-center gap-1 border-b border-line bg-panel/60 px-3 py-1.5">
          <span className="mr-1 font-mono text-[9px] uppercase tracking-[0.12em] text-faint">
            Sessions
          </span>
          {nonMainSessions.map((row) => (
            <button
              key={row.id}
              type="button"
              data-session-entry={row.id}
              onClick={() => {
                setViewingSessionId(row.id);
                setSessionsOpen(false);
              }}
              title={`${sessionKindLabel(row.sessionKind)} \u00b7 ${sessionStatusLabel(row.status)}`}
              className={`max-w-[240px] truncate rounded border px-1.5 py-0.5 font-mono text-[10.5px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                viewingSessionId === row.id
                  ? 'border-accent/40 bg-accent/15 text-accent'
                  : 'border-line bg-surface text-muted hover:border-line-strong hover:text-ink'
              }`}
            >
              {sessionKindLabel(row.sessionKind)} {'\u00b7'} {row.label.trim() || row.id}
            </button>
          ))}
        </div>
      ) : null}

      <div
        ref={listRef}
        onScroll={handleListScroll}
        data-thread-scroll
        className="min-h-[120px] flex-1 overflow-y-auto px-3 pb-5 pt-3"
        aria-live="polite"
      >
        <div ref={contentRef} className="assistant-col space-y-3">
          {viewingSession ? (
            <div data-session-viewer={viewingSession.id} className="min-w-0">
              <div className="sticky top-0 z-10 -mx-3 -mt-3 mb-3 border-b border-line bg-surface/95 px-3 py-2 backdrop-blur">
                <div className="flex min-w-0 items-center gap-1.5">
                  <button
                    type="button"
                    data-session-back
                    onClick={() => setViewingSessionId(null)}
                    title="Back to the orchestrator"
                    className="inline-flex min-w-0 items-center gap-1 rounded border border-line bg-panel/70 px-1.5 py-0.5 text-[11.5px] text-muted transition-colors hover:border-accent/40 hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                  >
                    <ChevronLeft className="h-3 w-3 shrink-0" aria-hidden="true" />
                    <span className="min-w-0 truncate">
                      {sessionBreadcrumb(sessions, viewingSession.id)}
                    </span>
                  </button>
                  <span className="ml-auto shrink-0 rounded-full border border-line bg-bg px-1.5 py-0.5 font-mono text-[9px] uppercase tracking-[0.08em] text-muted">
                    {sessionKindLabel(viewingSession.sessionKind)} {'\u00b7'}{' '}
                    {sessionStatusLabel(viewingSession.status)}
                  </span>
                </div>
                {sessionSiblingRows.length ? (
                  <div className="mt-1 flex flex-wrap gap-1">
                    {sessionSiblingRows.map((row) => (
                      <button
                        key={row.id}
                        type="button"
                        data-session-sibling={row.id}
                        onClick={() => setViewingSessionId(row.id)}
                        title={`${sessionKindLabel(row.sessionKind)} \u00b7 ${sessionStatusLabel(row.status)}`}
                        className="max-w-[220px] truncate rounded border border-line bg-panel px-1.5 py-0.5 font-mono text-[10.5px] text-muted transition-colors hover:border-line-strong hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                      >
                        {sessionKindLabel(row.sessionKind)} {'\u00b7'} {row.label.trim() || row.id}
                      </button>
                    ))}
                  </div>
                ) : null}
              </div>
              {sessionEventsLoading ? (
                <p className="flex items-center gap-2 px-1 text-[11.5px] text-muted">
                  <Loader2 className="h-3 w-3 animate-spin text-accent" aria-hidden="true" />
                  Reading sessionâ€¦
                </p>
              ) : sessionEventsError ? (
                <p
                  role="alert"
                  className="rounded border border-err/35 bg-err/10 px-2 py-1 text-[11.5px] leading-4 text-ink"
                >
                  {sessionEventsError}
                </p>
              ) : sessionWatcherId(viewingSession) ? (
                sessionTurns.length ? (
                  <div
                    data-watcher-session-transcript={viewingSession.id}
                    className="min-w-0"
                  >
                    {sessionTurns.map((turn) =>
                      renderTurn(turn, watcherScopes.get(turn.id))
                    )}
                  </div>
                ) : (
                  <p className="px-1 text-[11.5px] text-faint">
                    No messages recorded for this watcher yet.
                  </p>
                )
              ) : sessionEvents.length ? (
                <AssistantScopeStream
                  turn={{ id: -1, role: 'assistant', content: '', events: sessionEvents }}
                  meta={executionScopeEventMeta(
                    sessionEvents,
                    viewingSession.eventScopeId || 's1',
                    sessionIsTerminal(viewingSession.status)
                  )}
                  nowMs={nowMs}
                  onReplyPermission={replyPermission}
                  onShowTerminal={showTerminal}
                />
              ) : (
                <p className="px-1 text-[11.5px] text-faint">
                  No events recorded for this session yet.
                </p>
              )}
            </div>
          ) : (
            <>
              {configured === false ? (
                <div className="rounded-xl border border-warn/35 bg-warn/10 p-2.5 text-[13px] leading-[1.55] text-ink">
                  <div className="mb-1 flex items-center gap-1.5 font-medium">
                    <KeyRound className="h-3.5 w-3.5 text-warn" aria-hidden="true" />
                    Assistant setup
                  </div>
                  <p className="text-muted">
                    No AI provider is configured yet. Set the API URL, model and key here in the
                    browser. fnscope sends nothing until you do.
                  </p>
                  {onOpenSettings ? (
                    <button
                      type="button"
                      onClick={onOpenSettings}
                      className="mt-2 inline-flex items-center gap-1.5 rounded-md border border-accent bg-accent px-2 py-1 text-[12px] font-medium text-accent-ink hover:bg-accent/90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                    >
                      <Settings2 className="h-3.5 w-3.5" aria-hidden="true" />
                      Set up AI
                    </button>
                  ) : null}
                  <p className="mt-1.5 text-[11px] text-muted">
                    Works with OpenAI, Ollama, LM Studio and any OpenAI-compatible endpoint.
                  </p>
                </div>
              ) : turns.length === 0 && !busy ? (
                <p className="flex items-center gap-1.5 px-1 text-[11.5px] text-faint">
                  <Sparkles className="h-3 w-3 text-accent" aria-hidden="true" />
                  {fn
                    ? `Ask about ${fn.name}(); context stays local to this function.`
                    : 'Ask about the project, or tell the operator what to create, wire or open.'}
                </p>
              ) : null}

              {orderedTurns.map((turn) => renderTurn(turn, scopes.get(turn.id)))}

              {busy &&
              !turns.some(
                (turn) =>
                  turn.role === 'assistant' &&
                  turn.status === 'streaming' &&
                  (turn.events?.length ?? 0) > 0
              ) ? (
                <div
                  data-agent-idle
                  className="ml-1 flex items-center gap-2 py-2 text-[12.5px] text-muted"
                  aria-label="The assistant is starting"
                >
                  <span className="flex items-center gap-1" aria-hidden="true">
                    {[0, 1, 2].map((index) => (
                      <span
                        key={index}
                        className="h-1.5 w-1.5 animate-bounce rounded-full bg-accent motion-reduce:animate-none"
                        style={{ animationDelay: `${index * 130}ms` }}
                      />
                    ))}
                  </span>
                  <span className="animate-pulse motion-reduce:animate-none">Thinkingâ€¦</span>
                </div>
              ) : null}

              {error ? (
                <div
                  className="rounded-md border border-err/35 bg-err/10 p-2.5 text-[13px] leading-[1.55] text-ink"
                  role="alert"
                >
                  <p className="whitespace-pre-wrap">{error}</p>
                  {lastQuestion ? (
                    <button
                      type="button"
                      className="mt-1 text-[11.5px] font-medium text-accent underline-offset-2 hover:underline"
                      onClick={() => void ask(lastQuestion)}
                    >
                      Try again
                    </button>
                  ) : null}
                </div>
              ) : null}
            </>
          )}
        </div>
      </div>

      <WaitStrip scope={scope} />
      <PendingQuestionsPanel scope={scope} />
      <SuspendedTurnsCard scope={scope} />
      {showJump ? (
        <div className="flex shrink-0 justify-center py-0.5" data-jump-slot>
          <button
            type="button"
            data-jump-bottom
            data-jump-alert={jumpAlert ? 'true' : 'false'}
            onClick={jumpToBottom}
            aria-label="Jump to the latest message"
            title="Jump to the latest message"
            className="inline-flex h-8 items-center gap-1.5 rounded-full border border-line-strong bg-panel px-3 text-[11.5px] font-medium text-muted shadow-lg transition-colors hover:border-accent/50 hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            <ArrowDown className="h-3.5 w-3.5" aria-hidden="true" />
            Jump to latest
            {jumpAlert ? <span data-jump-streaming-dot className="h-1.5 w-1.5 animate-pulse rounded-full bg-accent motion-reduce:animate-none" aria-label="New output is streaming" /> : null}
          </button>
        </div>
      ) : null}

      <div className="assistant-col shrink-0">
        {neighbours.length > 0 && configured !== false && turns.length > 0 ? (
          <div className="border-t border-line/70 py-2">
            <div className="mb-1 font-mono text-[9.5px] font-medium uppercase tracking-[0.12em] text-faint">
              Go deeper {'\u00b7'} {include.length}/{MAX_INCLUDED}
            </div>
            <div className="flex flex-wrap gap-1.5">
              {neighbours.slice(0, 8).map((neighbour) => {
                const selected = include.includes(neighbour.id);
                const full = include.length >= MAX_INCLUDED;
                return (
                  <button
                    key={neighbour.id}
                    type="button"
                    aria-pressed={selected}
                    disabled={!selected && full}
                    title={`${neighbour.kind === 'caller' ? 'Caller' : 'Callee'} source is only sent when included`}
                    onClick={() => toggleNeighbour(neighbour.id)}
                    className={`inline-flex items-center gap-1 rounded-lg border px-2 py-0.5 text-[11px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                      selected
                        ? 'border-accent/40 bg-accent/15 text-accent'
                        : 'border-line bg-panel text-muted hover:border-line-strong hover:text-ink disabled:cursor-not-allowed disabled:opacity-45'
                    }`}
                  >
                    <span aria-hidden="true" className="text-faint">
                      {neighbour.kind === 'caller' ? '\u2191' : '\u2193'}
                    </span>
                    {neighbour.name}
                  </button>
                );
              })}
            </div>
          </div>
        ) : null}

        {mentions.length ? (
          <div className="flex flex-wrap items-center gap-1 border-t border-line/70 py-1.5">
            <span className="text-[10px] font-medium uppercase tracking-[0.12em] text-muted">
              Context
            </span>
            {mentions.map((entry) => (
              <span
                key={entry.id}
                className="inline-flex items-center gap-1 rounded border border-accent/25 bg-accent/[0.07] px-1.5 py-0.5 font-mono text-[10.5px] text-accent"
              >
                {entry.label}
                <button
                  type="button"
                  aria-label={`Remove ${entry.label} from context`}
                  onClick={() => removeMention(entry.id)}
                  className="rounded p-0.5 hover:bg-accent/15 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50"
                >
                  <X className="h-2.5 w-2.5" aria-hidden="true" />
                </button>
              </span>
            ))}
          </div>
        ) : null}

        {pendingApprovals.length ? (
          <div
            data-approval-strip
            className="space-y-1.5 border-t border-warn/35 bg-warn/10 px-2 py-2"
          >
            {pendingApprovals.map((approval) => (
              <div
                key={`${approval.scopeId}:${approval.callId}`}
                data-approval-banner={approval.scopeId}
                className="rounded-md border border-warn/40 bg-surface/95 px-2.5 py-2"
              >
                <p className="text-[9px] font-semibold uppercase tracking-[0.08em] text-warn">
                  Approval needed {'\u00b7'} #{approval.scopeId}
                </p>
                <p className="mt-0.5 break-words text-[12px] font-medium text-ink">
                  {approval.action} needs approval
                </p>
                {approval.preview ? (
                  <pre className="mt-1 max-h-24 overflow-auto whitespace-pre-wrap break-words rounded bg-bg/70 px-1.5 py-1 font-mono text-[11px] leading-4 text-muted">
                    {approval.preview}
                  </pre>
                ) : null}
                {approval.resources?.length ? (
                  <div className="mt-1 flex flex-wrap gap-1">
                    {approval.resources.map((resource) => (
                      <span
                        key={resource}
                        className="min-w-0 break-all rounded border border-line bg-surface/70 px-1 py-0.5 font-mono text-[10.5px] text-muted"
                      >
                        {resource}
                      </span>
                    ))}
                  </div>
                ) : null}
                <div className="mt-1.5 flex flex-wrap gap-1.5">
                  <button
                    type="button"
                    onClick={() => void replyPermission(approval.scopeId, approval.callId, 'once')}
                    className="rounded border border-accent bg-accent px-2 py-0.5 text-[10.5px] font-medium text-accent-ink hover:bg-accent/90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                  >
                    Allow once
                  </button>
                  <button
                    type="button"
                    onClick={() => void replyPermission(approval.scopeId, approval.callId, 'always')}
                    className="rounded border border-line bg-surface px-2 py-0.5 text-[10.5px] text-muted hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                  >
                    Always
                  </button>
                  <button
                    type="button"
                    onClick={() => void replyPermission(approval.scopeId, approval.callId, 'reject')}
                    className="rounded border border-line bg-surface px-2 py-0.5 text-[10.5px] text-muted hover:text-err focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                  >
                    Reject
                  </button>
                </div>
              </div>
            ))}
          </div>
        ) : null}

        <div className="pb-3 pt-3">
          <PendingQueue />
          {sessionIsReadOnly(viewingSession) ? (
            <div
              data-session-readonly
              className="flex items-start gap-2 rounded-xl border border-line bg-panel px-2.5 py-2"
            >
              <Lock className="mt-0.5 h-3.5 w-3.5 shrink-0 text-faint" aria-hidden="true" />
              <p className="min-w-0 text-[11.5px] leading-4 text-muted">
                Read-only sub-agent session - message the orchestrator to steer or redirect.
              </p>
            </div>
          ) : (
            <AssistantComposer
              variant="docked"
              value={question}
              onChange={(next) => {
                setQuestion(next);
                pingWatcherActivity('typing');
              }}
              onSubmit={() => {
                pingWatcherActivity('send');
                void ask(question);
              }}
              onFocus={() => pingWatcherActivity('focus')}
              placeholder={
                configured === false
                  ? 'Configure a model backend first'
                  : fn
                    ? `Ask about ${fn.name}()\u2026`
                    : 'Tell fnscope what to change\u2026'
              }
              ariaLabel={fn ? `Ask about ${fn.name}` : 'Workspace operator question'}
              textareaRef={inputRef}
              onOpenSettings={onOpenSettings}
              header={
                replyTo ? (
                  <div
                    data-reply-bar={replyTo.seq}
                    className="flex min-w-0 items-center gap-1.5 rounded-lg border border-accent/30 bg-accent/[0.07] px-2.5 py-1.5"
                  >
                    <Reply className="h-3 w-3 shrink-0 text-accent" aria-hidden="true" />
                    <span className="min-w-0 flex-1 truncate text-[11px] text-muted">
                      Replying to #m{replyTo.seq} {'\u00b7'} {replySnippet(replyTo.content)}
                    </span>
                    <button
                      type="button"
                      aria-label="Cancel reply"
                      title="Cancel reply"
                      onClick={() => setReplyTo(null)}
                      className="shrink-0 rounded p-0.5 text-faint hover:text-ink focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50"
                    >
                      <X className="h-3 w-3" aria-hidden="true" />
                    </button>
                  </div>
                ) : undefined
              }
              leading={
                <>
                  <button
                    type="button"
                    aria-label="Agent mode"
                    aria-pressed={mode === 'plan'}
                    title={
                      mode === 'plan'
                        ? 'Plan mode: read and inspect only'
                        : 'Build mode: tools may change the workspace'
                    }
                    onClick={() => setMode(mode === 'plan' ? 'build' : 'plan')}
                    className={`inline-flex h-6 items-center rounded-lg border px-2 text-[11px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                      mode === 'plan'
                        ? 'border-warn/40 bg-warn/15 text-warn'
                        : 'border-line bg-surface text-muted hover:border-line-strong hover:text-ink'
                    }`}
                  >
                    {mode === 'plan' ? 'Plan' : 'Build'}
                  </button>
                  <button
                    type="button"
                    aria-label="Tool access"
                    aria-pressed={access === 'limited'}
                    title={
                      access === 'limited'
                        ? 'Limited Access: writes and shells pause for approval'
                        : 'Full Access: standard workspace tools run without prompting'
                    }
                    onClick={() => setAccess(access === 'limited' ? 'full' : 'limited')}
                    className={`inline-flex h-6 items-center rounded-lg border px-2 text-[11px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                      access === 'limited'
                        ? 'border-warn/40 bg-warn/15 text-warn'
                        : 'border-line bg-surface text-muted hover:border-line-strong hover:text-ink'
                    }`}
                  >
                    {access === 'limited' ? 'Limited' : 'Full'}
                  </button>
                  {agentFocus ? (
                    <span className="inline-flex min-w-0 items-center gap-1 rounded-lg border border-line/70 bg-raised/60 px-1.5 py-0.5 text-[10.5px] text-muted">
                      <span className="max-w-[120px] truncate">{agentFocus.name}</span>
                      <button
                        type="button"
                        aria-label="Clear agent focus"
                        title="Clear agent focus"
                        onClick={clearAgentFocus}
                        className="rounded p-0.5 text-faint hover:text-ink focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50"
                      >
                        <X className="h-2.5 w-2.5" aria-hidden="true" />
                      </button>
                    </span>
                  ) : null}
                </>
              }
              trailing={
                <>
                  {vision ? (
                    <button
                      type="button"
                      aria-label="Attach viewport"
                      aria-pressed={attachViewport}
                      title="Attach a compact screenshot to the next question"
                      onClick={() => setAttachViewport(!attachViewport)}
                      className={`grid h-6 w-6 shrink-0 place-items-center rounded-md border transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                        attachViewport
                          ? 'border-accent/30 bg-accent/15 text-accent'
                          : 'border-transparent text-muted hover:bg-raised hover:text-ink'
                      }`}
                    >
                      <Camera className="h-3.5 w-3.5" aria-hidden="true" />
                    </button>
                  ) : null}
                  {voicePlugin ? (
                    <button
                      type="button"
                      aria-label={listening ? 'Stop voice input' : 'Start voice input'}
                      aria-pressed={listening}
                      title={listening ? 'Stop dictation' : 'Dictate with your voice'}
                      onClick={() => void toggleVoice()}
                      className={`grid h-6 w-6 shrink-0 place-items-center rounded-md border transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                        listening
                          ? 'animate-pulse border-accent/30 bg-accent/15 text-accent motion-reduce:animate-none'
                          : 'border-transparent text-muted hover:bg-raised hover:text-ink'
                      }`}
                    >
                      {listening ? (
                        <MicOff className="h-3.5 w-3.5" aria-hidden="true" />
                      ) : (
                        <Mic className="h-3.5 w-3.5" aria-hidden="true" />
                      )}
                    </button>
                  ) : null}
                </>
              }
            />
          )}
        </div>
      </div>
    </div>
  );

  return (
    <section
      ref={rootRef}
      id="fnscope-assistant-panel"
      aria-label="fnscope assistant"
      className="relative flex h-full w-full flex-col overflow-hidden bg-surface"
      onKeyDown={(event) => {
        if (event.key === 'Escape' && !inspectorOpen && !logOpen) {
          event.stopPropagation();
          onClose();
        }
      }}
    >
      <AssistantHeader
        headerLabel={headerLabel}
        engineName={engineName}
        engineVersion={engineVersion}
        engineAvailable={engineAvailable}
        toolMode={effectiveToolMode}
        toolModeEnvOverride={aiSettings?.toolModeEnvOverride === true}
        savingToolMode={savingToolMode}
        onToolModeChange={(next) => void changeToolMode(next)}
        sessions={headerSessions}
        viewingSessionId={viewingSessionId}
        onViewSession={(id) => {
          setViewingSessionId(id);
          setSessionsOpen(false);
        }}
        onShowAllSessions={() => {
          if (nonMainSessions.length) setSessionsOpen(true);
        }}
        externalSessionId={externalSessionId}
        copiedSession={copiedSession}
        onCopySession={() => void copySessionId()}
        onOpenLog={() => void openSessionLog()}
        nowMs={nowMs}
        busy={busy}
        canClear={turns.length > 0}
        onClear={() => void clearWorkingFocus()}
        onExport={(format) => void exportSession(format)}
        exporting={exporting}
        panelMode={panelMode}
        onDock={onDock}
        onFloat={onFloat}
        canPopOut={canPopOut}
        onPopOut={onPopOut}
        onOpenSettings={onOpenSettings}
        onClose={onClose}
        strip={strip}
        inspecting={inspecting}
        onInspect={openInspector}
      />

      {wide ? (
        <div className="flex min-h-0 flex-1">
          <AssistantSideRail
            steps={counts.steps}
            callers={counts.callers}
            drafts={drafts}
            inspecting={inspecting}
            onInspect={openInspector}
            onOpenWatchers={onOpenWatchers}
          />
          {mainBody}
        </div>
      ) : (
        mainBody
      )}

      <LiveStatusStrip onMoveToBackground={onMoveToBackground} />

      <BlueprintIssuesModal
        open={inspectorOpen}
        onClose={() => setInspectorOpen(false)}
        subtitle={headerLabel.full}
        inspection={inspection}
        inspecting={inspecting}
        fixing={fixingIssues}
        annotating={annotatingIssues}
        error={inspectionError}
        dismissed={dismissedIssues}
        onRecheck={() => runInspection()}
        onFix={(ids) => fixInspectionIssues(ids)}
        onAnnotate={(ids) => annotateInspectionIssues(ids)}
        onDismissIssue={dismissIssue}
      />

      {logOpen ? (
        <div
          role="dialog"
          aria-modal="true"
          aria-label="Assistant session log"
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-4"
          onMouseDown={(event) => {
            if (event.target === event.currentTarget) setLogOpen(false);
          }}
          onKeyDown={(event) => {
            if (event.key === 'Escape') setLogOpen(false);
          }}
        >
          <div className="flex max-h-[80vh] w-full max-w-2xl flex-col overflow-hidden rounded-xl border border-line-strong bg-panel shadow-2xl">
            <div className="flex shrink-0 items-center gap-2 border-b border-line px-4 py-3">
              <span className="text-[12px] font-medium text-ink">Session log</span>
              <span className="rounded-full border border-line bg-bg px-1.5 py-0.5 font-mono text-[9px] uppercase tracking-[0.08em] text-muted">
                {engineName}
              </span>
              <div className="flex-1" />
              <button
                type="button"
                aria-label="Close session log"
                onClick={() => setLogOpen(false)}
                className="grid h-6 w-6 place-items-center rounded text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
              >
                <X className="h-3.5 w-3.5" aria-hidden="true" />
              </button>
            </div>
            <div className="min-h-0 flex-1 space-y-4 overflow-auto px-4 py-3">
              <div className="space-y-1.5">
                <p className="text-[9.5px] font-medium uppercase tracking-[0.14em] text-faint">
                  Engine session
                </p>
                {externalSessionId ? (
                  <div className="flex items-start gap-2">
                    <code
                      title={externalSessionId}
                      className="min-w-0 flex-1 break-all rounded-md border border-line bg-bg px-2 py-1.5 font-mono text-[11px] text-ink"
                    >
                      {externalSessionId}
                    </code>
                    <button
                      type="button"
                      onClick={() => void copySessionId()}
                      aria-label="Copy engine session id"
                      className="inline-flex shrink-0 items-center gap-1 rounded-md border border-line bg-bg px-2 py-1.5 text-[10.5px] text-muted transition-colors hover:border-line-strong hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                    >
                      {copiedSession ? (
                        <Check className="h-3 w-3 text-ok" aria-hidden="true" />
                      ) : (
                        <Copy className="h-3 w-3" aria-hidden="true" />
                      )}
                      {copiedSession ? 'Copied' : 'Copy'}
                    </button>
                  </div>
                ) : (
                  <p className="text-[11px] text-faint">
                    No external engine session is bound to this conversation yet.
                  </p>
                )}
                {engineInfo?.session?.directory ? (
                  <p className="break-all font-mono text-[10px] text-faint">
                    Directory: {engineInfo.session.directory}
                  </p>
                ) : null}
              </div>
              <div className="space-y-1.5">
                <p className="text-[9.5px] font-medium uppercase tracking-[0.14em] text-faint">
                  Latest turn trace
                </p>
                {traceLoading ? (
                  <div className="flex items-center gap-2 py-2 text-[11px] text-muted">
                    <Loader2 className="h-3.5 w-3.5 animate-spin text-accent" aria-hidden="true" />
                    Reading traceâ€¦
                  </div>
                ) : traceError ? (
                  <p className="text-[11px] text-warn">{traceError}</p>
                ) : traceEntries.length === 0 ? (
                  <p className="text-[11px] text-faint">No trace entries for this turn yet.</p>
                ) : (
                  <ol className="space-y-1">
                    {traceEntries.map((entry) => (
                      <li
                        key={`${entry.scopeId}-${entry.seq}`}
                        className="rounded-md border border-line/70 bg-bg px-2 py-1.5 font-mono text-[10px] leading-4 text-muted"
                      >
                        <span className="text-faint">#{entry.seq}</span>{' '}
                        <span className="text-accent">{entry.stage}</span>{' '}
                        <span className="break-words text-ink">{entry.message}</span>
                      </li>
                    ))}
                  </ol>
                )}
              </div>
            </div>
          </div>
        </div>
      ) : null}
    </section>
  );
}
