import React, { useEffect, useMemo, useRef, useState } from 'react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import {
  Camera,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ChevronUp,
  Circle,
  Copy,
  Download,
  Eraser,
  ExternalLink,
  FileText,
  Focus,
  KeyRound,
  Loader2,
  Lock,
  Mic,
  MicOff,
  PictureInPicture2,
  Play,
  Reply,
  Settings2,
  ShieldAlert,
  Sparkles,
  Square,
  Terminal,
  Wrench,
  X,
  XCircle,
} from 'lucide-react';
import IconButton from '../components/IconButton';
import Badge from '../components/Badge';
import { useToast } from '../components/Toast';
import OperatorMark from '../components/OperatorMark';
import AssistantComposer from './AssistantComposer';
import { fetchChildScopes, useAssistant, type Turn } from './AssistantProvider';
import {
  fetchAgentSessionEvents,
  fetchAgentSessions,
  fetchAssistantEngine,
  fetchScopeEvents,
  fetchScopeTrace,
  fetchScopeWatchers,
  runScopeWatcher,
} from '../api';
import { terminalChipData, type ActionChipStatus } from './actions';
import {
  executionScopeEventMeta,
  executionScopes,
  isTurnTerminal,
  latestTasks,
  showsReplyBubble,
  type ExecutionScopeMeta,
} from './scopes';
import {
  pendingPermissions,
  scopeEventSteps,
  scopeGroups,
  type ScopeEventStep,
} from './agentEvents';
import {
  primaryScopeOf,
  subagentPhase,
  subagentPhaseLabel,
  subagentTitle,
  subagentViewId,
  taskChildHints,
  type TaskChildHint,
} from './subagents';
import { engineDisplayName, insertMessageRef, shortenSessionId, thinkingOptions } from './session';
import { toolModeBadge } from '../lib/toolMode';
import {
  sessionBreadcrumb,
  sessionIsReadOnly,
  sessionKindLabel,
  sessionSiblings,
  sessionStatusLabel,
} from './sessionViewer';
import { replyMetaItems, replyMetaTitle } from './replyMeta';
import { stagedWatcherPrompt, watcherVerdictLabel, watcherVerdictTone } from './watcher';
import ModelBrowser from '../ai/ModelBrowser';
import {
  activeVariantLabel,
  currentModelOption,
  isExternalEngine,
  modelOptionLabel,
  modelSourceOf,
  sourceModelsFor,
  variantLabel,
} from '../ai/models';
import type { BlueprintSeverity } from '../lib/blueprintCheck';
import type {
  AgentEventView,
  AgentSessionView,
  AgentTraceEntry,
  AssistantEngineInfo,
  WatcherRunResponse,
  WatcherScopeView,
} from '../lib/types';
import type { AssistantMention } from './askContext';
import { assistantContextBadge, assistantContextLine } from './context';
import { composerContextLabel, latestArchivedSeq, replySnippet } from './composer';
import {
  buildSessionExport,
  exportSessionFilename,
  renderSessionMarkdown,
} from './exportSession';
import { isNearBottom } from './scroll';

export interface AssistantPanelProps {
  /** Whether the persistent right dock is visible. */
  open: boolean;
  /** Closes the dock. */
  onClose: () => void;
  /** Contextual mention from a function, input, caller or step. */
  mention?: AssistantMention | null;
  /** Opens the shared browser AI setup dialog. */
  onOpenSettings?: () => void;
  /** Assistant seq the HUD asked to reveal; the drawer scrolls and flashes it. */
  highlightSeq?: number | null;
  /** Float the assistant over the canvas. */
  onFloat?: () => void;
  /** Open the assistant in a native window (Tauri only). */
  onPopOut?: () => void;
  canPopOut?: boolean;
}

const MAX_INCLUDED = 3;

/** One chip tone per severity, shared by the summary list and each row. */
const SEVERITY_CHIP: Record<BlueprintSeverity, string> = {
  error: 'border-err/40 bg-err/10 text-err',
  warning: 'border-warn/40 bg-warn/10 text-warn',
  info: 'border-accent/40 bg-accent/10 text-accent',
};

/** Slim one-line chip copy; only the consent gate expands into a card. */
const ACTION_STATUS: Record<ActionChipStatus, string> = {
  queued: 'Queued',
  running: 'Running',
  done: 'Done',
  failed: 'Failed',
  'confirmation-required': 'Needs approval',
  cancelled: 'Cancelled',
};

/**
 * Floating, non-modal assistant. It never holds a second copy of the project:
 * the shared provider sends the selected function, its source and immediate neighbours.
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
}: AssistantPanelProps) {
  const { push } = useToast();
  const {
    scope,
    fn,
    neighbours,
    configured,
    agentRuntime,
    aiSettings,
    catalog,
    saveModelChoice,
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
    blueprint,
    checking,
    blueprintError,
    applyingFix,
    findings,
    severityCounts,
    ask,
    stop,
    runBlueprintCheck,
    applyFinding,
    clearWorkingFocus,
    showTerminal,
    agentFocus,
    clearAgentFocus,
    replyTo,
    setReplyTo,
  } = useAssistant();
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
  /** Pinned task panel above the composer: expanded, folded to its header, or dismissed. */
  const [tasksPanel, setTasksPanel] = useState<'expanded' | 'folded' | 'closed'>('expanded');
  /** Work groups the user closed; keyed by turn id plus group id. */
  const [collapsedGroups, setCollapsedGroups] = useState<ReadonlySet<string>>(
    () => new Set()
  );
  const [nowMs, setNowMs] = useState(() => Date.now());
  const [exportOpen, setExportOpen] = useState(false);
  const exportRef = useRef<HTMLDivElement>(null);
  const [engineInfo, setEngineInfo] = useState<AssistantEngineInfo | null>(null);
  const [logOpen, setLogOpen] = useState(false);
  const [traceEntries, setTraceEntries] = useState<AgentTraceEntry[]>([]);
  const [traceLoading, setTraceLoading] = useState(false);
  const [traceError, setTraceError] = useState<string | null>(null);
  const [copiedSession, setCopiedSession] = useState(false);
  const [modelMenuOpen, setModelMenuOpen] = useState(false);
  const [variantMenuOpen, setVariantMenuOpen] = useState(false);
  /** fnscope session tree for this project, loaded while the drawer is open. */
  const [sessions, setSessions] = useState<AgentSessionView[]>([]);
  /** Whether the compact Sessions strip under the header is expanded. */
  const [sessionsOpen, setSessionsOpen] = useState(false);
  /** Non-main session opened read-only in the thread area; null is the orchestrator. */
  const [viewingSessionId, setViewingSessionId] = useState<string | null>(null);
  /** Child subagent trail opened in the thread area; last entry is the live view. */
  const [childTrail, setChildTrail] = useState<Array<{ turnId: number; childId: string }>>([]);
  const [sessionEvents, setSessionEvents] = useState<AgentEventView[]>([]);
  const [sessionEventsLoading, setSessionEventsLoading] = useState(false);
  const [sessionEventsError, setSessionEventsError] = useState<string | null>(null);
  /** Watcher profiles joined with this project's state for the supervisor strip. */
  const [watcherRows, setWatcherRows] = useState<WatcherScopeView[]>([]);
  /** Last manual check per watcher id; Stage reads the matching verdict. */
  const [watcherRuns, setWatcherRuns] = useState<Record<string, WatcherRunResponse>>({});
  const [watcherBusy, setWatcherBusy] = useState<string | null>(null);
  const [watcherError, setWatcherError] = useState<string | null>(null);

  const currentModelId = aiSettings?.model ?? catalog?.current.model ?? '';
  const selectedModelOption = currentModelOption(catalog?.models, currentModelId);
  const effectiveModelEngine = aiSettings?.agentRuntime ?? agentRuntime ?? 'auto';
  const composerModels = sourceModelsFor(catalog?.models ?? [], effectiveModelEngine);
  const currentThinking = aiSettings?.thinking ?? catalog?.current.thinking ?? '';
  const currentVariantOptions = thinkingOptions(selectedModelOption?.thinking);
  const modeBadge = toolModeBadge(aiSettings?.toolMode);
  const showModelControls =
    Boolean(aiSettings) &&
    !isExternalEngine(effectiveModelEngine) &&
    Boolean(currentModelId) &&
    (composerModels.length > 0 || Boolean(selectedModelOption));

  function saveComposerChoice(model: string, thinking: string, source?: string) {
    void saveModelChoice(model, thinking, source).catch((caught) => {
      push(caught instanceof Error ? caught.message : String(caught), 'error');
    });
  }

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

  useEffect(() => {
    const timer = window.setInterval(() => setNowMs(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, []);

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

  // The session tree is drawer state: reload it on open and on every project
  // switch, and drop a selection that belonged to the previous project.
  useEffect(() => {
    setViewingSessionId(null);
    setChildTrail([]);
    setSessionsOpen(false);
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

  // A selected session reads through the same event projection as a turn scope.
  useEffect(() => {
    if (!open || !scope || scope.compatibility || !viewingSessionId) {
      setSessionEvents([]);
      setSessionEventsError(null);
      setSessionEventsLoading(false);
      return undefined;
    }
    const controller = new AbortController();
    setSessionEventsLoading(true);
    setSessionEventsError(null);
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
    return () => controller.abort();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, scopeId, viewingSessionId]);

  // Watchers are project state: reload on open and project switch, and drop
  // stale runs so a Stage button never stages another project's verdict.
  useEffect(() => {
    setWatcherRuns({});
    setWatcherError(null);
    if (!open || !scope || scope.compatibility) {
      setWatcherRows([]);
      return undefined;
    }
    const controller = new AbortController();
    fetchScopeWatchers(scope, controller.signal)
      .then((rows) => {
        if (!controller.signal.aborted) setWatcherRows(rows);
      })
      .catch(() => {
        // An older server has no watcher route; the strip simply lists none.
        if (!controller.signal.aborted) setWatcherRows([]);
      });
    return () => controller.abort();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, scopeId]);

  const externalSessionId = engineInfo?.session?.externalSessionId ?? null;
  const engineName =
    engineInfo?.engine?.name ??
    engineDisplayName(engineInfo?.engineId ?? agentRuntime ?? undefined);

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

  /** Runs the read-only manual check; it stages a prompt and never sends a turn. */
  const runWatcherCheck = async (watcher: WatcherScopeView) => {
    if (!scope || scope.compatibility || watcherBusy) return;
    const id = watcher.profile.id;
    setWatcherBusy(id);
    setWatcherError(null);
    try {
      const run = await runScopeWatcher(scope, id);
      setWatcherRuns((previous) => ({ ...previous, [id]: run }));
      // Refresh the row so the last finding and session state stay current.
      fetchScopeWatchers(scope)
        .then((rows) => setWatcherRows(rows))
        .catch(() => undefined);
    } catch (caught) {
      setWatcherError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setWatcherBusy(null);
    }
  };

  /** Stage fills the composer for review; it must never call ask(). */
  const stageWatcherRun = (run: WatcherRunResponse) => {
    setQuestion(stagedWatcherPrompt(run));
    window.requestAnimationFrame(() => inputRef.current?.focus());
  };

  useEffect(() => {
    if (!exportOpen) return undefined;
    const onPointerDown = (event: PointerEvent) => {
      if (exportRef.current && !exportRef.current.contains(event.target as Node)) {
        setExportOpen(false);
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') setExportOpen(false);
    };
    document.addEventListener('pointerdown', onPointerDown);
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('pointerdown', onPointerDown);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, [exportOpen]);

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
    stickToBottom.current = true;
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

  // Dictation ends by filling the composer; returning focus keeps typing natural.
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
    // Sending is an explicit intent to follow the new turn even if the user had
    // scrolled up; streaming updates only follow when they were already at the bottom.
    // Count users instead of peeking at the last turn: the live assistant turn can
    // land in the same React batch as the user bubble.
    const userCount = turns.filter((turn) => turn.role === 'user').length;
    if (userCount !== lastUserCount.current) {
      if (userCount > lastUserCount.current) stickToBottom.current = true;
      lastUserCount.current = userCount;
    }
    if (pendingKey !== lastPendingKey.current) {
      if (pendingKey) stickToBottom.current = true;
      lastPendingKey.current = pendingKey;
    }
    if (!stickToBottom.current) return;
    scrollToBottom();
    // Markdown and font reflow land a frame after the commit; settle once more
    // so the final row is not left just below the fold.
    if (settleTimer.current) window.clearTimeout(settleTimer.current);
    settleTimer.current = window.setTimeout(() => {
      if (stickToBottom.current) scrollToBottom();
    }, 90);
  }, [turns, busy, pendingKey, scrollToBottom]);

  // The HUD expands to the latest reply without touching terminal focus. Hydration
  // may finish after the drawer opens, so wait for the data-seq node to exist.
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
    // Revealing older history is an intentional move away from the bottom.
    stickToBottom.current = false;
    node.scrollIntoView({ block: 'center', behavior: 'smooth' });
    setFlashedSeq(highlightSeq);
    const timer = window.setTimeout(() => {
      setFlashedSeq((current) => (current === highlightSeq ? null : current));
    }, 1800);
    return () => window.clearTimeout(timer);
  }, [open, highlightSeq, turns]);

  const lastQuestion = [...turns].reverse().find((turn) => turn.role === 'user')?.content;
  const scopes = useMemo(() => executionScopes(turns), [turns]);
  const pinnedTasks = useMemo(() => latestTasks(turns), [turns]);
  /** Only non-main rows get a pill; the orchestrator is the default view. */
  const nonMainSessions = sessions.filter((row) => row.sessionKind !== 'main');
  const viewingSession = viewingSessionId
    ? sessions.find((row) => row.id === viewingSessionId)
    : undefined;
  const sessionSiblingRows = viewingSession
    ? sessionSiblings(sessions, viewingSession.id)
    : [];
  const composerLabel = composerContextLabel(fn);
  const latestSeq = latestArchivedSeq(turns);
  const canSend = configured !== false && question.trim().length > 0;
  const scopeText = fn ? `${fn.name}() \u00b7 ${scope?.label ?? ''}` : scope?.label ?? '';
  const blueprintStatus = checking
    ? 'Checking\u2026'
    : blueprintError
      ? 'Error'
      : blueprint
        ? findings.length
          ? `Issues \u00b7 ${findings.length}`
          : 'Ready'
        : 'Not run';

  /** Clipboard write with a legacy fallback for insecure contexts. */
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
    if (!scope || turns.length === 0) return;
    const focus = fn
      ? { id: fn.id, name: fn.name, filePath: fn.filePath }
      : agentFocus
        ? {
            id: agentFocus.id,
            name: agentFocus.name,
            filePath: agentFocus.file ?? '',
          }
        : null;
    // Refresh persisted rows first so a mid-stream or stalled turn exports
    // everything SQLite already has, not just what SSE happened to deliver.
    let exportTurns = turns;
    const traces: Record<string, Awaited<ReturnType<typeof fetchScopeTrace>>> = {};
    if (!scope.compatibility) {
      exportTurns = await Promise.all(
        turns.map(async (turn) => {
          if (turn.role !== 'assistant' || typeof turn.seq !== 'number') return turn;
          const scopeId = `s${turn.seq}`;
          try {
            const [events, trace] = await Promise.all([
              fetchScopeEvents(scope, scopeId),
              fetchScopeTrace(scope, scopeId).catch(() => []),
            ]);
            const childScopes = await fetchChildScopes(scope, events.events, undefined, scopeId);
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
    setExportOpen(false);
    push(`Exported ${filename}`, 'success');
  };

  /** Reply targets one archived message; the provider persists the reference. */
  const startReply = (turn: Turn) => {    if (typeof turn.seq !== 'number') return;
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
          className="inline-flex items-center gap-1 rounded border border-transparent px-1 py-0.5 text-[11.5px] text-faint transition-colors hover:border-line hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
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
            className="inline-flex items-center gap-1 rounded border border-transparent px-1 py-0.5 text-[11.5px] text-faint transition-colors hover:border-line hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            <Reply className="h-2.5 w-2.5" aria-hidden="true" />
            Reply
          </button>
        ) : null}
        {metaItems.length ? (
          <span
            data-reply-meta
            title={replyMetaTitle(turn)}
            className="ml-1 hidden min-w-0 items-center truncate font-mono text-[10.5px] text-faint group-hover:inline-flex group-focus-within:inline-flex"
          >
            {metaItems.join(' \u00b7 ')}
          </span>
        ) : null}
      </div>
    );
  };

  /** Subtle archive reference: clicking appends the `@m<N>` mention to the composer. */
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
        className="inline-flex shrink-0 items-center rounded border border-line bg-surface/70 px-1 py-0.5 font-mono text-[11.5px] leading-4 text-faint transition-colors hover:border-accent/40 hover:text-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
      >
        #m{seq}
      </button>
    );
  };

  /** One Execution Scope: a collapsible step list inside a sealed frame. */
  const elapsedLabel = (step: ScopeEventStep): string => {
    if (typeof step.durationMs === 'number') {
      return `${Math.max(0, Math.round(step.durationMs / 1000))}s`;
    }
    if (step.state === 'working' && step.startedAt) {
      return `${Math.max(0, Math.floor((nowMs - step.startedAt) / 1000))}s`;
    }
    return '';
  };

  /** Opens a child scope; nested children keep the root turn id for Back. */
  const openSubagent = (turnId: number, childId: string) => {
    setViewingSessionId(null);
    setChildTrail((previous) => [
      ...previous,
      { turnId: previous[0]?.turnId ?? turnId, childId },
    ]);
  };

  /** Pops one level of the subagent trail; empty returns to the parent thread. */
  const closeSubagent = () => {
    setChildTrail((previous) => previous.slice(0, -1));
  };

  const renderScope = (turn: Turn, meta: ExecutionScopeMeta) => {
    const actions = turn.actions ?? [];
    const sealed = meta.state === 'sealed';
    const groups = scopeGroups(turn.events, sealed);
    // Task rows are numbered in render order; the k-th one opens `s<N>.<k>`.
    const taskHints = taskChildHints(meta.id, turn.events ?? []);
    const taskHintByOrdinal = new Map<number, TaskChildHint>();
    taskHints.forEach((hint, index) => taskHintByOrdinal.set(index + 1, hint));
    const taskOrdinalByStep = new Map<string, number>();
    let taskOrdinal = 0;
    for (const group of groups) {
      for (const step of group.steps) {
        if (step.tool === 'task') taskOrdinalByStep.set(step.id, ++taskOrdinal);
      }
    }
    const stepsId = `scope-steps-${meta.id}`;
    const keyFor = (groupIndex: number) => `${turn.id}:${groups[groupIndex]?.id ?? groupIndex}`;
    const groupCollapsed = (groupIndex: number) => collapsedGroups.has(keyFor(groupIndex));
    const toggleGroup = (groupIndex: number) => {
      const key = keyFor(groupIndex);
      setCollapsedGroups((previous) => {
        const next = new Set(previous);
        if (next.has(key)) next.delete(key);
        else next.add(key);
        return next;
      });
    };
    const allCollapsed =
      groups.length > 0 && groups.every((_, index) => groupCollapsed(index));
    // A flat render list keeps the step body in one place while letting each
    // group show its own `Used ...` header and the prose between groups.
    const units: Array<
      | { kind: 'message'; id: string; content: string }
      | { kind: 'group'; id: string; index: number }
      | { kind: 'step'; step: ScopeEventStep }
    > = [];
    groups.forEach((group, index) => {
      group.messages.forEach((message, messageIndex) => {
        units.push({
          kind: 'message',
          id: `${group.id}-message-${messageIndex}`,
          content: message,
        });
      });
      units.push({ kind: 'group', id: group.id, index });
      if (!groupCollapsed(index)) {
        group.steps.forEach((step) => units.push({ kind: 'step', step }));
      }
    });
    const footerIcon = sealed ? (
      <Lock className="h-2.5 w-2.5 shrink-0" aria-hidden="true" />
    ) : meta.phase === 'needs-approval' ? (
      <ShieldAlert className="h-2.5 w-2.5 shrink-0 text-warn" aria-hidden="true" />
    ) : (
      <Loader2 className="h-2.5 w-2.5 shrink-0 animate-spin text-accent" aria-hidden="true" />
    );
    return (
      <section
        data-execution-scope={meta.state}
        data-scope-id={meta.id}
        data-scope-collapsed={allCollapsed ? 'true' : 'false'}
        aria-label={`Execution scope ${meta.id}: ${meta.title}`}
        className="mb-4 min-w-0"
      >
        <ul
          id={stepsId}
          className="space-y-1"
          aria-label={`Execution scope ${meta.id} steps`}
        >
          {units.length
            ? units.map((unit) => {
                if (unit.kind === 'message') {
                  return (
                    <li
                      key={unit.id}
                      data-agent-event="InterimMessage"
                      className="my-2 flex min-w-0 items-start gap-2"
                    >
                      <OperatorMark size={12} className="mt-1 shrink-0 text-accent" />
                      <div className="assistant-markdown min-w-0 break-words text-[14px]">
                        <ReactMarkdown remarkPlugins={[remarkGfm]}>
                          {unit.content}
                        </ReactMarkdown>
                      </div>
                    </li>
                  );
                }
                if (unit.kind === 'group') {
                  const group = groups[unit.index];
                  const collapsed = groupCollapsed(unit.index);
                  const last = unit.index === groups.length - 1;
                  const label = group?.used.used
                    ? `Used ${group.used.used} ${group.used.categories}`
                    : 'Execution';
                  return (
                    <li
                      key={unit.id}
                      data-scope-group={label}
                      className="min-w-0 pt-1"
                    >
                      <button
                        type="button"
                        onClick={() => toggleGroup(unit.index)}
                        aria-expanded={!collapsed}
                        aria-controls={stepsId}
                        title={collapsed ? 'Open work group' : 'Close work group'}
                        className="group flex w-full min-w-0 items-center gap-2 rounded py-1 text-left transition-colors hover:bg-raised/30 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40"
                      >
                        {collapsed ? (
                          <ChevronRight className="h-3 w-3 shrink-0 text-faint" aria-hidden="true" />
                        ) : (
                          <ChevronDown className="h-3 w-3 shrink-0 text-faint" aria-hidden="true" />
                        )}
                        <span className="min-w-0 flex-1 truncate text-[13px] font-medium text-muted transition-colors group-hover:text-ink">
                          {label}
                        </span>
                        {last ? (
                          <>
                            <span
                              className={`shrink-0 font-mono text-[11.5px] uppercase tracking-[0.08em] ${
                                meta.phase === 'issues'
                                  ? 'text-err'
                                  : meta.phase === 'needs-approval'
                                    ? 'text-warn'
                                    : sealed
                                      ? 'text-faint'
                                      : 'text-accent'
                              }`}
                            >
                              {meta.phase === 'needs-approval'
                                ? 'approval'
                                : meta.phase === 'issues'
                                  ? 'issues'
                                  : sealed
                                    ? 'sealed'
                                    : 'working'}
                            </span>
                            <span
                              className="shrink-0 font-mono text-[11.5px] text-faint"
                              title={`Execution scope ${meta.id}`}
                            >
                              #{meta.id}
                            </span>
                          </>
                        ) : null}
                      </button>
                    </li>
                  );
                }
                const step = unit.step;
                if (step.kind === 'ThoughtStarted' || step.kind === 'ThoughtCompleted') {
                  return (
                    <li key={step.id} data-agent-event={step.kind} data-event-state={step.state} className="py-0.5 pl-5">
                      <details open={step.state === 'working'} className="py-0.5">
                        <summary className="flex cursor-pointer list-none select-none items-center gap-2 text-[13px] font-semibold text-ink [&::-webkit-details-marker]:hidden">
                          {step.state === 'working' ? (
                            <Loader2 className="h-3 w-3 shrink-0 animate-spin text-accent" aria-hidden="true" />
                          ) : (
                            <Check className="h-3 w-3 shrink-0 text-ok" aria-hidden="true" />
                          )}
                          <span className="shrink-0">Thought</span>
                          {step.summary ? (
                            <span
                              data-thought-summary
                              title={step.summary}
                              className="min-w-0 truncate font-normal text-muted"
                            >
                              {step.summary}
                            </span>
                          ) : null}
                          <span className="ml-auto shrink-0 font-mono text-[11.5px] font-normal tabular-nums text-faint">
                            {elapsedLabel(step)}
                          </span>
                        </summary>
                        {step.detail ? (
                          <div
                            data-thought-scroll={step.state === 'working' ? 'working' : undefined}
                            className="mt-0.5 max-h-80 overflow-y-auto overscroll-contain"
                          >
                            <p
                              data-thought-text={step.state === 'working' ? 'streaming' : 'frozen'}
                              className="min-w-0 whitespace-pre-wrap break-words text-[13px] leading-[1.5] text-muted"
                            >
                              {step.detail}
                            </p>
                          </div>
                        ) : null}
                      </details>
                    </li>
                  );
                }
                const icon =
                  step.state === 'done' ? (
                    <Check className="h-3 w-3 shrink-0 text-ok" aria-hidden="true" />
                  ) : step.state === 'failed' ? (
                    <XCircle className="h-3 w-3 shrink-0 text-err" aria-hidden="true" />
                  ) : step.state === 'approval' ? (
                    <ShieldAlert className="h-3 w-3 shrink-0 text-warn" aria-hidden="true" />
                  ) : step.state === 'working' ? (
                    <Loader2 className="h-3 w-3 shrink-0 animate-spin text-accent" aria-hidden="true" />
                  ) : (
                    <Circle className="h-3 w-3 shrink-0 text-faint" aria-hidden="true" />
                  );
                const duration = elapsedLabel(step);
                // Our labels use two spaces between the action word and its
                // target, so the first word can carry the emphasis.
                const [head, ...restParts] = step.label.split(/\s{2,}/);
                const tail = restParts.join('  ');
                const shellHead = step.shell ? 'Shell' : head;
                const shellTail = step.shell ? step.shell.command : tail;
                const taskOrdinalForStep = taskOrdinalByStep.get(step.id);
                const taskHint =
                  taskOrdinalForStep !== undefined
                    ? taskHintByOrdinal.get(taskOrdinalForStep)
                    : undefined;
                const childKnown =
                  taskHint !== undefined && turn.childScopes?.[taskHint.childId] !== undefined;
                return (
                  <li
                    key={step.id}
                    data-agent-event={step.kind}
                    data-event-state={step.state}
                    className="py-0.5 pl-5"
                  >
                    <div className="flex min-w-0 items-start gap-2">
                      <span className="mt-0.5 shrink-0">{icon}</span>
                      <div className="min-w-0 flex-1">
                        <div className="flex min-w-0 items-baseline gap-2">
                          <p className="min-w-0 break-words text-[13px] leading-[1.5] text-muted">
                            <span className="font-semibold text-ink">{shellHead}</span>
                            {shellTail ? (
                              <span className="ml-1.5 break-all font-mono text-[12.5px] text-muted">
                                {shellTail}
                              </span>
                            ) : null}
                            {step.simulated ? (
                              <span className="ml-1.5 inline-flex items-center rounded border border-warn/40 bg-warn/10 px-1 py-px align-middle font-mono text-[8.5px] font-semibold tracking-wide text-warn">
                                SIM
                              </span>
                            ) : null}
                          </p>
                          {duration ? (
                            <span className="shrink-0 font-mono text-[11.5px] tabular-nums text-faint">
                              {duration}
                            </span>
                          ) : null}
                        </div>
                        {taskHint ? (
                          <button
                            type="button"
                            data-subagent-open={taskHint.childId}
                            disabled={!childKnown}
                            title={
                              childKnown
                                ? `Open ${taskHint.childId} in its own live view`
                                : `Waiting for ${taskHint.childId} to appear`
                            }
                            onClick={() => openSubagent(turn.id, taskHint.childId)}
                            className="mt-1 inline-flex max-w-full items-center gap-1 rounded border border-accent/40 bg-accent/10 px-1.5 py-0.5 text-[10.5px] font-medium text-accent transition-colors hover:bg-accent/20 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-50"
                          >
                            {childKnown ? (
                              <ExternalLink className="h-2.5 w-2.5 shrink-0" aria-hidden="true" />
                            ) : (
                              <Loader2
                                className="h-2.5 w-2.5 shrink-0 animate-spin"
                                aria-hidden="true"
                              />
                            )}
                            <span className="truncate">
                              {childKnown ? 'Open subagent' : 'Discovering subagent'}
                            </span>
                            <span className="shrink-0 font-mono text-[10px] opacity-80">
                              {taskHint.childId}
                            </span>
                          </button>
                        ) : null}
                        {step.state === 'failed' && step.detail ? (
                          <p className="mt-0.5 min-w-0 whitespace-pre-wrap break-words font-mono text-[11.5px] leading-4 text-err">
                            {step.detail}
                          </p>
                        ) : null}
                        {step.file ? (
                          <details className="mt-1 rounded-md border border-line/60 bg-surface/30 px-2 py-1.5">
                            <summary className="flex cursor-pointer select-none items-center gap-2 font-mono text-[12.5px] text-muted">
                              <FileText className="h-3 w-3 shrink-0 text-accent" aria-hidden="true" />
                              <span className="min-w-0 break-words text-ink">{step.file.path}</span>
                              <span className="ml-auto shrink-0 text-ok">+{step.file.added}</span>
                              <span className="shrink-0 text-err">-{step.file.removed}</span>
                            </summary>
                            <pre className="mt-1 max-h-48 overflow-auto whitespace-pre-wrap break-words border-l border-line/60 pl-2 font-mono text-[11.5px] leading-4 text-faint">
                              {step.file.diff}
                            </pre>
                          </details>
                        ) : null}
                        {step.shell ? (
                          <details
                            data-shell-block={step.shell.id || 'shell'}
                            open={step.state === 'failed'}
                            className="group mt-1"
                          >
                            <summary className="flex cursor-pointer list-none select-none items-center gap-2 font-mono text-[11.5px] text-faint [&::-webkit-details-marker]:hidden">
                              <ChevronRight
                                className="h-2.5 w-2.5 shrink-0 transition-transform group-open:rotate-90"
                                aria-hidden="true"
                              />
                              <span className="text-muted">Output</span>
                              <span className="min-w-0 truncate">{step.shell.id || 'terminal'}</span>
                              <span
                                className={`ml-auto shrink-0 rounded border px-1 py-0.5 text-[8.5px] leading-3 ${
                                  step.shell.exitCode === null
                                    ? 'border-line bg-surface/60 text-faint'
                                    : step.shell.exitCode === 0
                                      ? 'border-ok/40 bg-ok/10 text-ok'
                                      : 'border-err/40 bg-err/10 text-err'
                                }`}
                              >
                                {step.shell.exitCode === null ? 'exit ?' : `exit ${step.shell.exitCode}`}
                              </span>
                              <button
                                type="button"
                                aria-label={`Open shell ${step.shell.id || ''} in the terminal`}
                                title="Open this shell in the terminal dock"
                                onClick={(event) => {
                                  event.preventDefault();
                                  event.stopPropagation();
                                  window.dispatchEvent(
                                    new CustomEvent('fnscope:open-terminal', {
                                      detail: { sessionId: step.shell?.id },
                                    })
                                  );
                                }}
                                className="shrink-0 rounded border border-line bg-surface/70 p-0.5 text-muted transition-colors hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                              >
                                <ExternalLink className="h-3 w-3" aria-hidden="true" />
                              </button>
                            </summary>
                            <pre
                              data-shell-command
                              className="mt-1 max-h-24 overflow-auto overscroll-contain whitespace-pre-wrap break-words border-l border-line/60 bg-bg/40 px-2 py-1 font-mono text-[11.5px] leading-4 text-ink"
                            >
                              <span className="select-none text-faint">$ </span>
                              {step.shell.command}
                            </pre>
                            {step.shell.output ? (
                              <pre
                                data-shell-output
                                className="mt-1 max-h-56 overflow-auto overscroll-contain whitespace-pre-wrap break-words border-l border-line/60 px-2 font-mono text-[11.5px] leading-4 text-faint"
                              >
                                {step.shell.output}
                              </pre>
                            ) : (
                              <p className="mt-1 font-mono text-[11.5px] leading-4 text-faint">
                                No output
                              </p>
                            )}
                          </details>
                        ) : null}
                        {step.output && !step.file ? (
                          <details
                            open={step.state === 'failed'}
                            className="group mt-1"
                          >
                            <summary className="flex cursor-pointer list-none select-none items-center gap-2 text-[11.5px] font-medium text-faint [&::-webkit-details-marker]:hidden">
                              <ChevronRight
                                className="h-2.5 w-2.5 shrink-0 transition-transform group-open:rotate-90"
                                aria-hidden="true"
                              />
                              Output {step.output.split('\n').length} lines
                            </summary>
                            <pre className="mt-1 max-h-48 overflow-auto whitespace-pre-wrap break-words border-l border-line/60 pl-2 font-mono text-[11.5px] leading-4 text-faint">
                              {step.output}
                            </pre>
                          </details>
                        ) : null}
                        {step.childScopeId && turn.childScopes?.[step.childScopeId] ? (
                          <details className="mt-1.5 rounded border border-line/70 bg-surface/50 px-2 py-1">
                            <summary className="cursor-pointer select-none text-[9.5px] font-medium text-muted">
                              Execute {'\u00b7'} {step.childScopeId}
                            </summary>
                            <ul className="mt-1 space-y-0.5">
                              {scopeEventSteps(turn.childScopes[step.childScopeId]).map((child) => (
                                <li
                                  key={child.id}
                                  className="min-w-0 whitespace-pre-wrap break-words font-mono text-[11.5px] leading-4 text-faint"
                                >
                                  {child.label}
                                  {child.detail ? ` - ${child.detail}` : ''}
                                </li>
                              ))}
                            </ul>
                          </details>
                        ) : null}
                        {step.kind === 'PermissionAsked' && step.callId ? (
                          <div
                            data-permission-card
                            className="mt-1.5 rounded border border-warn/40 bg-warn/10 px-2 py-1.5"
                          >
                            <p className="text-[9px] font-semibold uppercase tracking-[0.08em] text-warn">
                              Approval needed
                            </p>
                            {step.detail ? (
                              <pre
                                data-permission-preview
                                className="mt-1 max-h-40 overflow-auto overscroll-contain whitespace-pre-wrap break-words rounded bg-bg/70 px-1.5 py-1 font-mono text-[11.5px] leading-4 text-ink"
                              >
                                {step.detail}
                              </pre>
                            ) : null}
                            {step.resources?.length ? (
                              <div className="mt-1 flex flex-wrap gap-1">
                                {step.resources.map((resource) => (
                                  <span
                                    key={resource}
                                    className="min-w-0 break-all rounded border border-line bg-surface/70 px-1 py-0.5 font-mono text-[11px] text-muted"
                                  >
                                    {resource}
                                  </span>
                                ))}
                              </div>
                            ) : null}
                            <div className="mt-1.5 flex gap-1.5">
                              <button
                                type="button"
                                onClick={() => void replyPermission(meta.id, step.callId as string, 'once')}
                                className="rounded border border-accent bg-accent px-2 py-0.5 text-[10.5px] font-medium text-accent-ink hover:bg-accent/90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                              >
                                Allow once
                              </button>
                              <button
                                type="button"
                                onClick={() => void replyPermission(meta.id, step.callId as string, 'always')}
                                className="rounded border border-line bg-surface px-2 py-0.5 text-[10.5px] text-muted hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                              >
                                Always
                              </button>
                              <button
                                type="button"
                                onClick={() => void replyPermission(meta.id, step.callId as string, 'reject')}
                                className="rounded border border-line bg-surface px-2 py-0.5 text-[10.5px] text-muted hover:text-err focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                              >
                                Reject
                              </button>
                            </div>
                          </div>
                        ) : null}
                      </div>
                    </div>
                  </li>
                );
              })
            : null}
          {!turn.events?.length && actions.map((chip) => {
            const terminalResult =
              chip.status === 'done' && chip.envelope.verb === 'terminal'
                ? terminalChipData(chip.data)
                : null;
            const terminalSession = terminalResult?.sessionId ?? null;
            const gated = chip.status === 'confirmation-required';
            const icon =
              chip.status === 'done' ? (
                <Check className="h-3 w-3 shrink-0 text-ok" aria-hidden="true" />
              ) : chip.status === 'failed' || chip.status === 'cancelled' ? (
                <XCircle className="h-3 w-3 shrink-0 text-err" aria-hidden="true" />
              ) : gated ? (
                <ShieldAlert className="h-3 w-3 shrink-0 text-warn" aria-hidden="true" />
              ) : chip.status === 'running' ? (
                <Loader2 className="h-3 w-3 shrink-0 animate-spin text-accent" aria-hidden="true" />
              ) : (
                <Circle className="h-3 w-3 shrink-0 text-faint" aria-hidden="true" />
              );
            return (
              <li
                key={chip.id}
                data-action-chip={chip.status}
                className={
                  gated
                    ? 'rounded-md border border-warn/40 bg-warn/10 px-2 py-1.5'
                    : 'px-1 py-0.5'
                }
              >
                <div className="flex min-w-0 items-start gap-1.5">
                  <span className="mt-0.5 shrink-0">{icon}</span>
                  <div className="min-w-0 flex-1">
                    <div className="flex min-w-0 flex-wrap items-center gap-x-1.5 gap-y-0.5">
                      <span className="shrink-0 text-[12px] font-medium text-ink">
                        {ACTION_STATUS[chip.status]}
                      </span>
                      <span className="shrink-0 text-[11.5px] text-faint">{'\u00b7'}</span>
                      <span className="min-w-0 break-words font-mono text-[9.5px] text-muted">
                        {chip.envelope.verb}.{chip.envelope.action}
                      </span>
                    </div>
                    {gated ? null : (
                      <p
                        className="mt-0.5 min-w-0 whitespace-pre-wrap break-words text-[12px] leading-4 text-faint"
                        title={[chip.error, chip.envelope.reason, chip.message]
                          .filter(Boolean)
                          .join(' \u00b7 ')}
                      >
                        {chip.message}
                      </p>
                    )}
                    {gated ? (
                      <div className="mt-1.5">
                        {chip.envelope.reason ? (
                          <p className="mb-1 break-words text-[12px] leading-4 text-muted">
                            {chip.envelope.reason}
                          </p>
                        ) : null}
                        <p className="whitespace-pre-wrap break-words rounded bg-warn/5 px-1.5 py-1 font-mono text-[12px] leading-4 text-ink">
                          {chip.preview ?? chip.message}
                        </p>
                      </div>
                    ) : null}
                    {terminalResult ? (
                      <div
                        data-terminal-result={terminalResult.status ?? 'done'}
                        className="mt-1.5 min-w-0 rounded border border-line bg-bg/60 px-2 py-1.5"
                      >
                        {terminalResult.status === 'awaiting_input' ||
                        terminalResult.status === 'running' ? (
                          <p
                            className={`mb-1 font-mono text-[9.5px] uppercase tracking-[0.1em] ${
                              terminalResult.status === 'awaiting_input'
                                ? 'text-warn'
                                : 'text-accent'
                            }`}
                          >
                            {terminalResult.status === 'awaiting_input'
                              ? 'Awaiting input'
                              : 'Still running'}
                          </p>
                        ) : null}
                        {terminalResult.digest ? (
                          <pre
                            data-terminal-part="digest"
                            className="max-h-32 overflow-y-auto overscroll-contain whitespace-pre-wrap break-words font-mono text-[12px] leading-4 text-muted"
                          >
                            {terminalResult.digest}
                          </pre>
                        ) : null}
                        {terminalResult.tail ? (
                          <pre
                            data-terminal-part="tail"
                            className={`max-h-32 overflow-y-auto overscroll-contain whitespace-pre-wrap break-words font-mono text-[12px] leading-4 text-muted ${
                              terminalResult.digest ? 'mt-1 border-t border-line/60 pt-1' : ''
                            }`}
                          >
                            {terminalResult.tail}
                          </pre>
                        ) : null}
                        {terminalSession ? (
                          <button
                            type="button"
                            onClick={() => showTerminal(terminalSession)}
                            className="mt-1.5 inline-flex items-center gap-1 rounded border border-line bg-surface px-1.5 py-0.5 text-[10.5px] font-medium text-muted hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                          >
                            <Terminal className="h-2.5 w-2.5" aria-hidden="true" />
                            Show Terminal
                          </button>
                        ) : null}
                      </div>
                    ) : null}
                  </div>
                </div>
              </li>
            );
          })}
        </ul>
        <footer
          data-scope-footer={meta.state}
          className={`mt-1 flex min-w-0 items-center gap-1.5 font-mono text-[9px] uppercase tracking-[0.1em] ${
            sealed ? 'text-faint' : meta.phase === 'needs-approval' ? 'text-warn' : 'text-accent'
          }`}
        >
          {footerIcon}
          <span className="min-w-0 break-words">{meta.footer}</span>
          <span className="shrink-0 text-faint/60">{'\u00b7'}</span>
          <span className="shrink-0 normal-case">#{meta.id}</span>
        </footer>
      </section>
    );
  };

  if (!open || !scope) return null;

  /** Compact supervisor strip: one row per watcher, run and stage actions. */
  const renderWatcherStrip = () => {
    if (!scope || watcherRows.length === 0) return null;
    const enabledCount = watcherRows.filter((row) => row.enabled).length;
    return (
      <section
        data-watcher-strip
        aria-label="Watchers"
        className="shrink-0 border-t border-line/70 bg-panel/40 px-3 py-2"
      >
        <div className="mb-1 flex items-center gap-1.5">
          <span className="font-mono text-[9px] font-medium uppercase tracking-[0.12em] text-faint">
            Watchers
          </span>
          <span className="font-mono text-[9px] text-faint">
            {enabledCount}/{watcherRows.length} on
          </span>
        </div>
        <ul className="space-y-1">
          {watcherRows.map((row) => {
            const run = watcherRuns[row.profile.id];
            return (
              <li key={row.profile.id} data-watcher-row={row.profile.id} className="min-w-0">
                <div className="flex min-w-0 items-center gap-1.5">
                  <span
                    className={`h-1.5 w-1.5 shrink-0 rounded-full ${row.enabled ? 'bg-ok' : 'bg-faint'}`}
                    title={row.enabled ? 'Enabled for this project' : 'Disabled for this project'}
                    aria-hidden="true"
                  />
                  <span className="min-w-0 shrink truncate text-[11px] font-medium text-ink">
                    {row.profile.name}
                  </span>
                  <span
                    className="min-w-0 flex-1 truncate font-mono text-[9.5px] text-faint"
                    title={row.lastFinding || row.profile.instructions}
                  >
                    {row.lastFinding || (row.enabled ? 'Idle' : 'Off')}
                  </span>
                  <button
                    type="button"
                    onClick={() => void runWatcherCheck(row)}
                    disabled={watcherBusy !== null}
                    title="Run the read-only check now; it never sends a turn"
                    className="inline-flex shrink-0 items-center gap-1 rounded border border-line bg-surface px-1.5 py-0.5 text-[10px] font-medium text-muted transition-colors hover:border-line-strong hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-50"
                  >
                    {watcherBusy === row.profile.id ? (
                      <Loader2 className="h-2.5 w-2.5 animate-spin" aria-hidden="true" />
                    ) : (
                      <Play className="h-2.5 w-2.5" aria-hidden="true" />
                    )}
                    Run check
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      if (run) stageWatcherRun(run);
                    }}
                    disabled={!run}
                    title="Fill the composer with the staged prompt; nothing is sent"
                    className="inline-flex shrink-0 items-center gap-1 rounded border border-accent/40 bg-accent/10 px-1.5 py-0.5 text-[10px] font-medium text-accent transition-colors hover:bg-accent/20 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40"
                  >
                    Stage
                  </button>
                </div>
                {run ? (
                  <div
                    data-watcher-verdict
                    className="mt-1 rounded border border-line bg-surface/70 px-2 py-1.5"
                  >
                    <div className="flex min-w-0 flex-wrap items-center gap-1">
                      <Badge tone={watcherVerdictTone(run.verdict)}>
                        {watcherVerdictLabel(run.verdict)}
                      </Badge>
                      <span className="min-w-0 text-[10.5px] leading-4 text-muted">
                        {run.rationale}
                      </span>
                    </div>
                    {run.findings.length ? (
                      <ul className="mt-1 space-y-0.5">
                        {run.findings.slice(0, 4).map((finding) => (
                          <li key={finding.key} className="flex min-w-0 items-start gap-1">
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
                            <span className="min-w-0 break-words text-[10.5px] leading-4 text-muted">
                              <span className="text-ink">{finding.title}</span>
                              {finding.detail ? ` \u00b7 ${finding.detail}` : ''}
                            </span>
                          </li>
                        ))}
                      </ul>
                    ) : null}
                    {run.findings.length > 4 ? (
                      <p className="mt-0.5 font-mono text-[9.5px] text-faint">
                        +{run.findings.length - 4} more findings
                      </p>
                    ) : null}
                  </div>
                ) : null}
              </li>
            );
          })}
        </ul>
        {watcherError ? (
          <p role="alert" className="mt-1 text-[10.5px] leading-4 text-err">
            {watcherError}
          </p>
        ) : null}
      </section>
    );
  };

  return (
    <section
      id="fnscope-assistant-panel"
      aria-label="fnscope assistant"
      className="flex h-full w-full flex-col overflow-hidden bg-surface"
      onKeyDown={(event) => {
        if (event.key === 'Escape') {
          event.stopPropagation();
          onClose();
        }
      }}
    >
        <header className="flex shrink-0 items-center gap-2 border-b border-line px-3 py-2">
          {/* The mark alone identifies the assistant; the pill names the scope. */}
          <span
            className="grid h-6 w-6 shrink-0 place-items-center rounded-full bg-accent/15 text-accent"
            title="fnscope assistant"
          >
            <OperatorMark size={14} />
          </span>
          <span
            className="min-w-0 flex-1 truncate rounded-full border border-line bg-panel/70 px-2 py-0.5 font-mono text-[10px] text-muted"
            title={`${scope.label}${fn ? ` \u00b7 ${fn.filePath}:${fn.line}` : ''}`}
          >
            {scopeText}
          </span>
          {agentRuntime ? (
            <span
              title={`Assistant turns run through the ${engineName} engine`}
              className="shrink-0 rounded-full border border-line bg-bg px-1.5 py-0.5 font-mono text-[9px] uppercase tracking-[0.08em] text-muted"
            >
              {engineName}
            </span>
          ) : null}
          {modeBadge ? (
            <span
              title={`Tool mode: ${modeBadge}`}
              className="shrink-0 rounded-full border border-line bg-bg px-1.5 py-0.5 font-mono text-[9px] uppercase tracking-[0.08em] text-muted"
            >
              {modeBadge}
            </span>
          ) : null}
          {externalSessionId ? (
            <button
              type="button"
              onClick={() => void openSessionLog()}
              title={`Open session log · ${externalSessionId}`}
              aria-label={`Open session log for ${externalSessionId}`}
              className="shrink-0 rounded-full border border-line bg-bg px-1.5 py-0.5 font-mono text-[9px] text-muted transition-colors hover:border-accent/50 hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
            >
              {shortenSessionId(externalSessionId)}
            </button>
          ) : null}
          {nonMainSessions.length ? (
            <button
              type="button"
              aria-expanded={sessionsOpen}
              onClick={() => setSessionsOpen((current) => !current)}
              title="Open a sub-agent or watcher session read-only"
              className="shrink-0 rounded-full border border-line bg-bg px-1.5 py-0.5 font-mono text-[9px] uppercase tracking-[0.08em] text-muted transition-colors hover:border-accent/50 hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
            >
              Sessions {nonMainSessions.length}
            </button>
          ) : null}
          <div className="flex shrink-0 items-center gap-0.5">
            <IconButton
              label="Clear Working Focus"
              size="sm"
              disabled={busy || turns.length === 0}
              onClick={() => void clearWorkingFocus()}
              title="Start a new working focus; every message stays archived in SQLite"
            >
              <Eraser className="h-3.5 w-3.5" aria-hidden="true" />
            </IconButton>
            <div ref={exportRef} className="relative">
              <IconButton
                label="Export session"
                size="sm"
                disabled={turns.length === 0}
                aria-expanded={exportOpen}
                aria-haspopup="menu"
                onClick={() => setExportOpen((current) => !current)}
                title="Export this session as Markdown or JSON"
              >
                <Download className="h-3.5 w-3.5" aria-hidden="true" />
              </IconButton>
              {exportOpen ? (
                <div
                  role="menu"
                  aria-label="Export session format"
                  data-session-export-menu
                  className="absolute right-0 top-full z-30 mt-1 w-44 overflow-hidden rounded-md border border-line-strong bg-panel shadow-2xl"
                >
                  <button
                    type="button"
                    role="menuitem"
                    onClick={() => exportSession('md')}
                    className="flex w-full items-center gap-2 px-2.5 py-1.5 text-left text-[11.5px] text-ink transition-colors hover:bg-raised focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                  >
                    <FileText className="h-3.5 w-3.5 text-muted" aria-hidden="true" />
                    Markdown (.md)
                  </button>
                  <button
                    type="button"
                    role="menuitem"
                    onClick={() => exportSession('json')}
                    className="flex w-full items-center gap-2 px-2.5 py-1.5 text-left text-[11.5px] text-ink transition-colors hover:bg-raised focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                  >
                    <Download className="h-3.5 w-3.5 text-muted" aria-hidden="true" />
                    JSON (.json)
                  </button>
                </div>
              ) : null}
            </div>
            {onFloat ? (
              <IconButton
                label="Float assistant"
                size="sm"
                onClick={onFloat}
                title="Float the assistant over the canvas"
              >
                <PictureInPicture2 className="h-3.5 w-3.5" aria-hidden="true" />
              </IconButton>
            ) : null}
            {canPopOut && onPopOut ? (
              <IconButton
                label="Pop out assistant"
                size="sm"
                onClick={onPopOut}
                title="Pop out to a native window"
              >
                <ExternalLink className="h-3.5 w-3.5" aria-hidden="true" />
              </IconButton>
            ) : null}
            {onOpenSettings ? (
              <IconButton
                label="AI setup"
                size="sm"
                onClick={onOpenSettings}
                title="Set up the AI provider"
              >
                <Settings2 className="h-3.5 w-3.5" aria-hidden="true" />
              </IconButton>
            ) : null}
            <IconButton label="Close assistant" size="sm" onClick={onClose}>
              <X className="h-3.5 w-3.5" aria-hidden="true" />
            </IconButton>
          </div>
        </header>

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
                  setChildTrail([]);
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

        <section
          data-blueprint-panel
          aria-label="Blueprint check"
          className="shrink-0 border-b border-line px-3 py-2"
        >
          <div className="flex items-center gap-2 rounded-md border border-line bg-panel px-2.5 py-1.5">
            <ShieldAlert className="h-3.5 w-3.5 shrink-0 text-accent" aria-hidden="true" />
            <span className="min-w-0 flex-1 truncate text-[11px] text-muted">
              <span className="font-medium text-ink">Blueprint</span>
              <span className="text-faint"> {'\u00b7'} </span>
              {blueprintStatus}
            </span>
            <button
              type="button"
              onClick={() => void runBlueprintCheck()}
              disabled={checking}
              aria-label="Inspect Blueprint"
              title="Inspect Blueprint"
              className="inline-flex shrink-0 items-center gap-1 rounded border border-line bg-surface px-2 py-0.5 text-[11px] font-medium text-muted transition-colors hover:border-line-strong hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-50"
            >
              {checking ? (
                <Loader2 className="h-3 w-3 animate-spin" aria-hidden="true" />
              ) : (
                <ShieldAlert className="h-3 w-3" aria-hidden="true" />
              )}
              Inspect
            </button>
          </div>

          {blueprintError ? (
            <p
              role="alert"
              className="mt-1.5 rounded border border-err/35 bg-err/10 px-2 py-1 text-[11.5px] leading-4 text-ink"
            >
              {blueprintError}
            </p>
          ) : null}

          {blueprint ? (
            <>
              <p className="mt-1.5 font-mono text-[11.5px] tabular-nums text-faint">
                {severityCounts.error} errors {'\u00b7'} {severityCounts.warning} warnings{' '}
                {'\u00b7'} {severityCounts.info} info {'\u00b7'} checked{' '}
                {blueprint.checked.schemas} schemas {'\u00b7'} {blueprint.checked.drafts} drafts{' '}
                {'\u00b7'} {blueprint.checked.edges} edges {'\u00b7'} {blueprint.checked.rules} rules
              </p>
              {findings.length ? (
                <ul className="mt-1 max-h-[190px] space-y-1 overflow-y-auto overscroll-contain pr-0.5">
                  {findings.map((finding) => (
                    <li
                      key={finding.id}
                      data-blueprint-finding={finding.id}
                      className="border border-line bg-panel px-2 py-1.5"
                    >
                      <div className="flex items-center gap-1.5">
                        <span
                          className={`shrink-0 border px-1 py-0.5 font-mono text-[8.5px] uppercase tracking-[0.1em] ${SEVERITY_CHIP[finding.severity]}`}
                        >
                          {finding.severity}
                        </span>
                        <span
                          className="min-w-0 flex-1 truncate font-mono text-[11.5px] text-faint"
                          title={`${finding.rule} \u00b7 ${finding.targetKind}:${finding.targetId}`}
                        >
                          {finding.rule} {'\u00b7'} {finding.targetKind}:{finding.targetId}
                        </span>
                        {finding.patch ? (
                          <button
                            type="button"
                            onClick={() => void applyFinding(finding)}
                            disabled={Boolean(applyingFix)}
                            title="Apply this deterministic fix and re-check"
                            className="inline-flex shrink-0 items-center gap-1 rounded border border-accent/40 bg-accent/10 px-1.5 py-0.5 text-[10px] font-medium text-accent hover:bg-accent/20 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-50"
                          >
                            {applyingFix === finding.id ? (
                              <Loader2 className="h-2.5 w-2.5 animate-spin" aria-hidden="true" />
                            ) : (
                              <Wrench className="h-2.5 w-2.5" aria-hidden="true" />
                            )}
                            Apply Fix
                          </button>
                        ) : null}
                      </div>
                      <p className="mt-1 text-[11.5px] leading-4 text-muted">{finding.message}</p>
                    </li>
                  ))}
                </ul>
              ) : (
                <p className="mt-1 text-[11px] text-muted">
                  No blueprint findings. Schemas, drafts and wires agree.
                </p>
              )}
            </>
          ) : null}
        </section>

        <div
          ref={listRef}
          onScroll={() => {
            const list = listRef.current;
            if (!list) return;
            stickToBottom.current = isNearBottom(list);
          }}
          data-thread-scroll
          className="min-h-[170px] flex-1 overflow-y-auto px-3 py-3 pb-16"
          aria-live="polite"
        >
          <div ref={contentRef} className="space-y-3">
          {childTrail.length ? (
            (() => {
              const openChild = childTrail[childTrail.length - 1];
              if (!openChild) return null;
              const parentTurn =
                turns.find((turn) => turn.id === openChild.turnId) ??
                turns.find(
                  (turn) =>
                    typeof turn.seq === 'number' &&
                    `s${turn.seq}` === primaryScopeOf(openChild.childId)
                );
              const childEvents = parentTurn?.childScopes?.[openChild.childId];
              const parentScopeId =
                primaryScopeOf(openChild.childId) ??
                (parentTurn && typeof parentTurn.seq === 'number'
                  ? `s${parentTurn.seq}`
                  : '');
              const hints = parentScopeId
                ? taskChildHints(parentScopeId, parentTurn?.events ?? [])
                : [];
              const title = subagentTitle(openChild.childId, childEvents, hints);
              const parentSealed = parentTurn ? isTurnTerminal(parentTurn.status) : false;
              const phase = subagentPhase(childEvents, parentSealed);
              const meta = executionScopeEventMeta(
                childEvents ?? [],
                openChild.childId,
                parentSealed
              );
              // Nested children stay flat on the root turn; this view owns its own.
              const nestedChildren = Object.fromEntries(
                Object.entries(parentTurn?.childScopes ?? {}).filter(([childId]) =>
                  childId.startsWith(`${openChild.childId}.`)
                )
              );
              const childTurn: Turn = {
                id: subagentViewId(openChild.childId),
                role: 'assistant',
                content: '',
                events: childEvents ?? [],
                ...(Object.keys(nestedChildren).length
                  ? { childScopes: nestedChildren }
                  : {}),
              };
              const backTarget =
                childTrail.length > 1 ? childTrail[childTrail.length - 2]?.childId : null;
              return (
                <div data-subagent-view={openChild.childId} className="min-w-0">
                  <div className="sticky top-0 z-10 -mx-3 -mt-3 mb-3 border-b border-line bg-surface/95 px-3 py-2 backdrop-blur">
                    <div className="flex min-w-0 items-center gap-1.5">
                      <button
                        type="button"
                        data-subagent-back
                        onClick={closeSubagent}
                        title={backTarget ? `Back to ${backTarget}` : 'Back to the parent thread'}
                        className="inline-flex min-w-0 items-center gap-1 rounded border border-line bg-panel/70 px-1.5 py-0.5 text-[11.5px] text-muted transition-colors hover:border-accent/40 hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                      >
                        <ChevronLeft className="h-3 w-3 shrink-0" aria-hidden="true" />
                        <span className="min-w-0 truncate">
                          {backTarget ?? 'Back to parent'}
                        </span>
                      </button>
                      <span
                        data-subagent-phase={phase}
                        className={`ml-auto shrink-0 rounded-full border px-1.5 py-0.5 font-mono text-[9px] uppercase tracking-[0.08em] ${
                          phase === 'failed'
                            ? 'border-err/40 bg-err/10 text-err'
                            : phase === 'working'
                              ? 'border-accent/40 bg-accent/10 text-accent'
                              : 'border-line bg-bg text-muted'
                        }`}
                      >
                        {subagentPhaseLabel(phase)}
                      </span>
                    </div>
                    <div className="mt-1 flex min-w-0 items-baseline gap-1.5">
                      <span
                        className="min-w-0 flex-1 truncate text-[12px] font-medium text-ink"
                        title={title}
                      >
                        {title}
                      </span>
                      <span className="shrink-0 rounded border border-line bg-bg px-1 py-0.5 font-mono text-[9.5px] text-faint">
                        {openChild.childId}
                      </span>
                    </div>
                  </div>
                  {childEvents === undefined ? (
                    <p className="flex items-center gap-2 px-1 text-[11.5px] text-muted">
                      <Loader2 className="h-3 w-3 animate-spin text-accent" aria-hidden="true" />
                      Waiting for the subagent scope to appear…
                    </p>
                  ) : (
                    renderScope(childTurn, meta)
                  )}
                </div>
              );
            })()
          ) : viewingSession ? (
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
                  Reading session events…
                </p>
              ) : sessionEventsError ? (
                <p
                  role="alert"
                  className="rounded border border-err/35 bg-err/10 px-2 py-1 text-[11.5px] leading-4 text-ink"
                >
                  {sessionEventsError}
                </p>
              ) : sessionEvents.length ? (
                renderScope(
                  { id: -1, role: 'assistant', content: '', events: sessionEvents },
                  executionScopeEventMeta(sessionEvents, viewingSession.eventScopeId || 's1')
                )
              ) : (
                <p className="px-1 text-[11.5px] text-faint">
                  No events recorded for this session yet.
                </p>
              )}
            </div>
          ) : (
          <>
          {configured === false ? (
            <div className="rounded-md border border-warn/35 bg-warn/10 p-2.5 text-[13.5px] leading-[1.55] text-ink">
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

          {turns.map((turn) =>
            turn.role === 'user' ? (
              <div
                key={turn.id}
                data-seq={typeof turn.seq === 'number' ? turn.seq : undefined}
                className={`ml-auto min-w-0 max-w-[85%] rounded-xl border border-line bg-raised/70 px-3 py-2 text-[14.5px] leading-[1.55] text-ink [overflow-wrap:anywhere]${
                  flashedSeq === turn.seq ? ' ring-2 ring-accent/60' : ''
                }`}
              >
                <span className="sr-only">You asked</span>
                {turn.replyTo ? (
                  <p
                    data-reply-ref={turn.replyTo.seq}
                    className="mb-1 min-w-0 break-words rounded border border-line bg-surface/60 px-1.5 py-0.5 font-mono text-[11.5px] text-faint"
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
            ) : (
              (() => {
                const scopeMeta = scopes.get(turn.id);
                // The scope carries the live trace; an empty reply bubble under a
                // working scope is noise, so the message card appears with its text.
                const hasReply = showsReplyBubble(turn.content);
                return (
                  <React.Fragment key={turn.id}>
                    {scopeMeta ? renderScope(turn, scopeMeta) : null}
                    {hasReply ? (
                      <div
                        data-seq={typeof turn.seq === 'number' ? turn.seq : undefined}
                        className={`group mr-2 min-w-0 py-1${flashedSeq === turn.seq ? ' ring-2 ring-accent/60' : ''}`}
                      >
                        <div className="mb-1 flex min-w-0 items-center gap-1.5">
                          <OperatorMark size={12} className="shrink-0 text-accent" />
                          <span className="ml-auto flex shrink-0 items-center gap-1.5">
                            {renderSeqRef(turn)}
                            {turn.context &&
                            (turn.context.callers > 0 || turn.context.steps > 0) ? (
                              <span
                                className="inline-flex shrink-0 items-center rounded border border-line bg-panel px-1 py-0.5 font-mono text-[11.5px] text-faint"
                                title={assistantContextLine(turn.context)}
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
              })()
            )
          )}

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
                    className="h-1.5 w-1.5 animate-bounce rounded-full bg-accent"
                    style={{ animationDelay: `${index * 130}ms` }}
                  />
                ))}
              </span>
              <span className="animate-pulse">Thinking…</span>
            </div>
          ) : null}

          {error ? (
            <div className="rounded-md border border-err/35 bg-err/10 p-2.5 text-[13.5px] leading-[1.55] text-ink" role="alert">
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

        {neighbours.length > 0 && configured !== false && turns.length > 0 ? (
          <div className="shrink-0 border-t border-line/70 px-3 py-2">
            <div className="mb-1 font-mono text-[9.5px] font-medium uppercase tracking-[0.12em] text-faint">
              Go deeper {'\u00b7'} {include.length}/{MAX_INCLUDED}
            </div>
            <div className="flex flex-wrap gap-1">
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
                    className={`rounded border px-1.5 py-0.5 font-mono text-[10.5px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                      selected
                        ? 'border-accent/40 bg-accent/15 text-accent'
                        : 'border-line bg-panel text-muted hover:border-line-strong hover:text-ink disabled:cursor-not-allowed disabled:opacity-45'
                    }`}
                  >
                    {neighbour.kind === 'caller' ? '\u2191' : '\u2193'} {neighbour.name}
                  </button>
                );
              })}
            </div>
          </div>
        ) : null}

        {mentions.length ? (
          <div className="flex shrink-0 flex-wrap items-center gap-1 border-t border-line/70 bg-wash/40 px-3 py-1.5">
            <span className="text-[10.5px] font-medium uppercase tracking-[0.12em] text-muted">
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
            className="shrink-0 space-y-1.5 border-t border-warn/35 bg-warn/10 px-3 py-2"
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
                        className="min-w-0 break-all rounded border border-line bg-surface/70 px-1 py-0.5 font-mono text-[11px] text-muted"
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

        {renderWatcherStrip()}

        {pinnedTasks.length && tasksPanel !== 'expanded' ? (
          <div className="flex shrink-0 border-t border-line/70 bg-panel/95 px-2.5 py-1 backdrop-blur">
            <button
              type="button"
              onClick={() => setTasksPanel('expanded')}
              aria-expanded={tasksPanel === 'folded'}
              aria-label="Show tasks panel"
              className="inline-flex h-5 min-w-0 items-center gap-1 rounded-md px-1.5 text-[10.5px] font-medium text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
            >
              <ChevronDown className="h-3 w-3 shrink-0" aria-hidden="true" />
              <span className="shrink-0 uppercase tracking-[0.06em]">
                Tasks {pinnedTasks.filter((task) => task.status === 'completed').length}/
                {pinnedTasks.length}
              </span>
              {tasksPanel === 'folded' &&
              pinnedTasks.find((task) => task.status === 'in_progress') ? (
                <span className="min-w-0 truncate font-normal text-faint">
                  {'\u00b7'} {pinnedTasks.find((task) => task.status === 'in_progress')?.title}
                </span>
              ) : null}
            </button>
          </div>
        ) : null}

        {pinnedTasks.length && tasksPanel === 'expanded' ? (
          <section
            data-tasks-pinned
            aria-label="Current tasks"
            className="shrink-0 border-t border-line/70 bg-panel/95 px-3 py-1.5 backdrop-blur"
          >
            <div className="flex min-w-0 items-center gap-1">
              <button
                type="button"
                onClick={() => setTasksPanel('folded')}
                aria-expanded="true"
                aria-label="Fold tasks panel"
                title="Fold tasks"
                className="flex min-w-0 flex-1 items-baseline gap-1.5 rounded-sm text-left text-[10.5px] font-semibold uppercase tracking-[0.08em] text-muted hover:text-ink focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50"
              >
                <span className="shrink-0">
                  Tasks {pinnedTasks.filter((task) => task.status === 'completed').length}/
                  {pinnedTasks.length}
                </span>
                {pinnedTasks.find((task) => task.status === 'in_progress') ? (
                  <span className="min-w-0 truncate font-normal normal-case tracking-normal text-faint">
                    {'\u00b7'} {pinnedTasks.find((task) => task.status === 'in_progress')?.title}
                  </span>
                ) : null}
                <ChevronUp className="ml-auto h-3 w-3 shrink-0 text-faint" aria-hidden="true" />
              </button>
              <button
                type="button"
                onClick={() => setTasksPanel('closed')}
                aria-label="Close tasks panel"
                title="Close tasks"
                className="shrink-0 rounded p-0.5 text-faint hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50"
              >
                <X className="h-3 w-3" aria-hidden="true" />
              </button>
            </div>
            <ul className="mt-1 max-h-24 space-y-0.5 overflow-y-auto overscroll-contain pr-0.5">
              {pinnedTasks.map((task) => (
                <li
                  key={task.id}
                  className="flex min-w-0 items-start gap-1.5 text-[11.5px] leading-[1.45]"
                >
                  {task.status === 'completed' ? (
                    <Check className="mt-0.5 h-3 w-3 shrink-0 text-ok" aria-hidden="true" />
                  ) : task.status === 'in_progress' ? (
                    <Loader2
                      className="mt-0.5 h-3 w-3 shrink-0 animate-spin text-accent"
                      aria-hidden="true"
                    />
                  ) : (
                    <Square className="mt-0.5 h-3 w-3 shrink-0 text-faint" aria-hidden="true" />
                  )}
                  <span
                    className={
                      task.status === 'completed'
                        ? 'min-w-0 break-words text-faint line-through'
                        : 'min-w-0 break-words text-muted'
                    }
                  >
                    {task.title}
                  </span>
                </li>
              ))}
            </ul>
          </section>
        ) : null}

        <div className="shrink-0 border-t border-line bg-surface px-2.5 py-2">
          {sessionIsReadOnly(viewingSession) ? (
            <div
              data-session-readonly
              className="flex items-start gap-2 rounded-lg border border-line bg-panel px-2.5 py-2"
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
            onChange={setQuestion}
            onSubmit={() => void ask(question)}
            placeholder={
              configured === false
                ? 'Configure a model backend first'
                : fn
                  ? `Ask about ${fn.name}()\u2026`
                  : 'Tell fnscope what to change\u2026'
            }
            ariaLabel={fn ? `Ask about ${fn.name}` : 'Workspace operator question'}
            textareaRef={inputRef}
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
                {showModelControls ? (
                  <div className="relative flex shrink-0 items-center gap-1">
                    <button
                      type="button"
                      aria-haspopup="listbox"
                      aria-expanded={modelMenuOpen}
                      aria-label="Model"
                      title={currentModelId}
                      onClick={() => {
                        setVariantMenuOpen(false);
                        setModelMenuOpen((open) => !open);
                      }}
                      className="inline-flex h-6 max-w-[190px] items-center gap-1 rounded-md px-1.5 text-[11px] font-medium text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                    >
                      <span className="truncate">
                        {modelOptionLabel(selectedModelOption, currentModelId)}
                      </span>
                      {selectedModelOption?.free ? (
                        <span className="shrink-0 rounded border border-ok/35 bg-ok/10 px-1 py-px font-mono text-[9px] leading-3 text-ok">
                          Free
                        </span>
                      ) : null}
                      <ChevronDown className="h-3 w-3 shrink-0 text-faint" aria-hidden="true" />
                    </button>
                    {currentVariantOptions.length > 1 ? (
                      <button
                        type="button"
                        aria-haspopup="menu"
                        aria-expanded={variantMenuOpen}
                        aria-label="Thinking"
                        title="Reasoning effort"
                        onClick={() => {
                          setModelMenuOpen(false);
                          setVariantMenuOpen((open) => !open);
                        }}
                        className="inline-flex h-6 items-center gap-0.5 rounded-md px-1.5 text-[11px] font-medium text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                      >
                        {activeVariantLabel(currentThinking)}
                        <ChevronDown className="h-3 w-3 text-faint" aria-hidden="true" />
                      </button>
                    ) : null}
                    {modelMenuOpen ? (
                      <>
                        <button
                          type="button"
                          className="fixed inset-0 z-40 cursor-default"
                          aria-label="Close model picker"
                          onClick={() => setModelMenuOpen(false)}
                        />
                        <div className="absolute bottom-full left-0 z-50 mb-2 w-[min(420px,calc(100vw-2rem))] overflow-hidden rounded-lg border border-line-strong bg-surface shadow-2xl">
                          <ModelBrowser
                            className="h-[300px] rounded-none border-0"
                            models={catalog?.models ?? []}
                            selectedModel={currentModelId}
                            selectedThinking={currentThinking}
                            engineId={effectiveModelEngine}
                            onChoose={(choice) => {
                              saveComposerChoice(choice.model, choice.thinking, choice.source);
                            }}
                            onDone={() => setModelMenuOpen(false)}
                          />
                        </div>
                      </>
                    ) : null}
                    {variantMenuOpen ? (
                      <>
                        <button
                          type="button"
                          className="fixed inset-0 z-40 cursor-default"
                          aria-label="Close thinking menu"
                          onClick={() => setVariantMenuOpen(false)}
                        />
                        <div
                          role="menu"
                          aria-label="Thinking"
                          className="absolute bottom-full left-0 z-50 mb-2 w-[132px] rounded-lg border border-line-strong bg-surface p-1 shadow-2xl"
                        >
                          {currentVariantOptions.map((option) => (
                            <button
                              key={option}
                              type="button"
                              role="menuitemradio"
                              aria-checked={variantLabel(currentThinking) === variantLabel(option)}
                              onClick={() => {
                                setVariantMenuOpen(false);
                                saveComposerChoice(
                                  currentModelId,
                                  option === 'default' ? '' : option,
                                  selectedModelOption
                                    ? modelSourceOf(selectedModelOption)
                                    : aiSettings?.modelSource
                                );
                              }}
                              className={`flex w-full items-center justify-between rounded px-2 py-1.5 text-left text-[11.5px] transition-colors hover:bg-raised/70 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50 ${
                                variantLabel(currentThinking) === variantLabel(option)
                                  ? 'bg-accent/10 font-medium text-ink'
                                  : 'text-muted'
                              }`}
                            >
                              {variantLabel(option)}
                            </button>
                          ))}
                        </div>
                      </>
                    ) : null}
                  </div>
                ) : null}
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
                  className={`inline-flex h-6 items-center rounded-md px-1.5 text-[11px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                    mode === 'plan'
                      ? 'bg-warn/15 text-warn'
                      : 'text-muted hover:bg-raised hover:text-ink'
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
                  className={`inline-flex h-6 items-center rounded-md px-1.5 text-[11px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                    access === 'limited'
                      ? 'bg-warn/15 text-warn'
                      : 'text-muted hover:bg-raised hover:text-ink'
                  }`}
                >
                  {access === 'limited' ? 'Limited' : 'Full'}
                </button>
                {agentFocus ? (
                  <span className="inline-flex min-w-0 items-center gap-1 rounded-md border border-line/70 bg-raised/60 px-1.5 py-0.5 text-[10.5px] text-muted">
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
                        ? 'animate-pulse border-accent/30 bg-accent/15 text-accent'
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
              <IconButton
                label="Close session log"
                size="sm"
                onClick={() => setLogOpen(false)}
              >
                <X className="h-3.5 w-3.5" aria-hidden="true" />
              </IconButton>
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
                    Reading trace…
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
