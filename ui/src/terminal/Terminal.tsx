import React, {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from 'react';
import {
  ExternalLink,
  Eye,
  History,
  Maximize2,
  Minimize2,
  PictureInPicture2,
  Square,
  Terminal as TerminalIcon,
  Trash2,
  X,
} from 'lucide-react';
import {
  ApiError,
  createTerminalSession,
  deleteTerminalSession,
  listTerminalSessions,
} from '../api';
import { desktopInvoke, isDesktopShell } from '../platform/desktop';
import {
  pathCompletionContext,
  promptFor,
  quoteCompletion,
  shortCwd,
  suggestCommands,
} from './terminalInput';
import {
  getUiState,
  setUiState,
  subscribeUiState,
} from '../state/uiState';
import type { TerminalSessionView, TerminalStatus } from '../types/index';
import type { TerminalDocument, TerminalTone } from './document';
import RenderDocument from './RenderDocument';
import { formatTerminalOutput, stripAnsi } from './registry';
import PtyTerminal from './PtyTerminal';
import TerminalTabs from './TerminalTabs';
import {
  CARDS_TAB_KEY,
  mergeTerminalSessions,
  panelDomId,
  planFirstTerminalOpen,
  tabDomId,
} from './tabs';

/** Shape returned by the Rust `terminal_run` command. */
interface TerminalResult {
  output: string;
  cwd: string;
  code: number;
  invalidate: boolean;
  truncated?: boolean;
}

/** Shape returned by `terminal_start`; `immediate` finishes `cd`/errors. */
interface StartResult {
  cwd: string;
  immediate: PollResult | null;
}

/** One chunk plus final state from `terminal_poll`. */
interface PollResult {
  text: string;
  done: boolean;
  cwd: string;
  code: number;
  invalidate: boolean;
  truncated: boolean;
  cancelled: boolean;
  timedOut: boolean;
}

/** One in-flight command and its poll bookkeeping. */
interface ActiveRun {
  runId: string;
  entryId: number;
  timer: number;
  startedAt: number;
  command: string;
  text: string;
}

interface CommandEntry {
  kind: 'command';
  id: number;
  command: string;
  prompt: string;
  status: 'running' | 'ok' | 'error';
  code?: number;
  durationMs?: number;
  raw?: string;
  document?: TerminalDocument;
}

interface NoticeEntry {
  kind: 'notice';
  id: number;
  tone: TerminalTone;
  text: string;
}

type TerminalEntry = CommandEntry | NoticeEntry;

/** One row in the prompt completion list. */
interface Suggestion {
  value: string;
  label: string;
  detail?: string;
}

/** One filesystem completion returned by Rust. */
interface PathCompletion {
  value: string;
  isDir: boolean;
}

export interface TerminalProps {
  open: boolean;
  height: number;
  /** Absolute directory chosen by Open folder; null lets the shell use its cwd. */
  cwd: string | null;
  onClose: () => void;
  onHeightChange: (height: number) => void;
  /** Float the terminal over the canvas instead of docking it to the bottom. */
  onFloat?: () => void;
  /** Open the terminal in a native window (Tauri only). */
  onPopOut?: () => void;
  canPopOut?: boolean;
  /** Called after a successful fnscope scan/open so the workspace can reload. */
  onWorkspaceChanged: () => void | Promise<void>;
  /** Reports the running command so the status bar can show it. */
  onActivity?: (activity: { command: string; startedAt: number } | null) => void;
}

/** Maps a notice tone to the small left border used by the entry list. */
const NOTICE_BORDER: Record<TerminalTone, string> = {
  default: 'border-l-line-strong',
  muted: 'border-l-line-strong',
  ok: 'border-l-ok',
  warn: 'border-l-warn',
  err: 'border-l-err',
  accent: 'border-l-accent',
};

/** Cross-platform starters plus fnscope's own commands. */
const COMMON_COMMANDS = [
  'clear',
  'cls',
  'help',
  'ls',
  'dir',
  'pwd',
  'cd',
  'git status',
  'git diff',
  'git log --oneline -10',
  'cargo test',
  'cargo build',
  'cargo fmt --all -- --check',
  'npm test',
  'node --version',
  'fnscope scan .',
  'fnscope open .',
  'fnscope projects',
  'fnscope forget .',
];

const HELP_DOCUMENT: TerminalDocument = {
  version: 1,
  blocks: [
    {
      kind: 'keyValue',
      title: 'Shortcuts',
      entries: [
        { key: 'Ctrl+J', value: 'Toggle this terminal' },
        { key: 'Ctrl+L', value: 'Clear the log (same as clear / cls)' },
        { key: 'Tab', value: 'Complete the highlighted suggestion' },
        { key: 'Enter', value: 'Run exactly what you typed' },
        { key: 'Up / Down', value: 'Move through suggestions, then history' },
        { key: 'Maximize', value: 'Expand the terminal to the workspace view' },
      ],
    },
    {
      kind: 'list',
      title: 'Built-in commands',
      items: [
        { text: 'clear / cls — clear the log' },
        { text: 'help — show this panel' },
      ],
    },
    {
      kind: 'text',
      text: 'Everything else runs through the platform shell in the active workspace. Output is parsed into readable blocks; Raw shows the exact text.',
      tone: 'muted',
    },
  ],
};

/**
 * Floating command dock. The panel itself never changes the canvas layout; the
 * typing line sits at the top and formatted output scrolls underneath. One
 * command runs per Enter through the platform shell. Autocomplete uses history
 * first, then a small cross-platform starter list.
 */
export default function Terminal({
  open,
  height,
  cwd,
  onClose,
  onHeightChange,
  onFloat,
  onPopOut,
  canPopOut = false,
  onWorkspaceChanged,
  onActivity,
}: TerminalProps) {
  const [entries, setEntries] = useState<TerminalEntry[]>([]);
  const [sessionCwd, setSessionCwd] = useState<string | null>(cwd);
  const [value, setValue] = useState('');
  const uiState = useSyncExternalStore(subscribeUiState, getUiState, getUiState);
  const history = uiState.terminalHistory;
  const maximized = uiState.terminalMaximized;
  // A closed terminal must not remember the full-workspace flag and reopen huge.
  useEffect(() => {
    if (!open && maximized) setUiState({ terminalMaximized: false });
  }, [open, maximized]);
  const terminalTab = uiState.terminalTab;
  const terminalSessionId = uiState.terminalSessionId;
  const [ptySessions, setPtySessions] = useState<TerminalSessionView[]>([]);
  const [ptyNotice, setPtyNotice] = useState<string | null>(null);
  const [ptyLoading, setPtyLoading] = useState(false);
  /** Sequence of the last direct tab click; null after a programmatic select. */
  const [focusRequest, setFocusRequest] = useState<{ sessionId: string; seq: number } | null>(
    null
  );
  const [historyIndex, setHistoryIndex] = useState(-1);
  const [busy, setBusy] = useState(false);
  const [showRaw, setShowRaw] = useState(false);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [pathSuggestions, setPathSuggestions] = useState<PathCompletion[]>([]);
  const [suggestionsOpen, setSuggestionsOpen] = useState(false);
  const [suggestionIndex, setSuggestionIndex] = useState(0);
  const [jumpTarget, setJumpTarget] = useState<number | null>(null);
  const [copiedLog, setCopiedLog] = useState(false);
  const logRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const resizeRef = useRef<{ startY: number; startHeight: number } | null>(null);
  const suppressAutoScroll = useRef(false);
  const nextId = useRef(1);
  /** Increments on every direct tab selection so the xterm can consume it once. */
  const focusSeq = useRef(0);
  /** One bounded re-list per missing session id before any fallback. */
  const missingLookup = useRef<{
    id: string;
    status: 'pending' | 'checked' | 'failed';
  } | null>(null);
  /** The one streamed command this panel is polling. */
  const activeRun = useRef<ActiveRun | null>(null);
  /** True once this opening of the panel has listed/created PTY sessions. */
  const ptyOpened = useRef(false);
  /** Guards double clicks on `+` and the first-open create. */
  const creatingShell = useRef(false);
  const terminalCwdRef = useRef(cwd);
  terminalCwdRef.current = cwd;

  useEffect(() => {
    if (cwd) setSessionCwd(cwd);
  }, [cwd]);

  /** Creates one user shell and selects it; failure keeps Cards with a notice. */
  const createShell = useCallback(async (): Promise<TerminalSessionView | null> => {
    if (creatingShell.current) return null;
    creatingShell.current = true;
    setPtyNotice(null);
    try {
      const created = await createTerminalSession({
        owner: 'user',
        cwd: terminalCwdRef.current ?? undefined,
        rows: 24,
        cols: 80,
      });
      setPtySessions((current) =>
        current.some((session) => session.id === created.id) ? current : [...current, created]
      );
      setUiState({ terminalTab: 'pty', terminalSessionId: created.id });
      return created;
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      setPtyNotice(`Could not start a shell: ${message}`);
      setUiState({ terminalTab: 'cards' });
      return null;
    } finally {
      creatingShell.current = false;
    }
  }, []);

  // PTY sessions are server-owned; list once per opening so a server restart
  // does not leave a stale tab, then create the first shell when none exists.
  useEffect(() => {
    if (!open) {
      ptyOpened.current = false;
      return;
    }
    if (ptyOpened.current) return;
    ptyOpened.current = true;
    let cancelled = false;
    setPtyLoading(true);
    setPtyNotice(null);
    void listTerminalSessions()
      .then(async (sessions) => {
        if (cancelled) return;
        setPtySessions(sessions);
        const plan = planFirstTerminalOpen(sessions, getUiState().terminalSessionId);
        if (plan.kind === 'keep') return;
        if (plan.kind === 'select') {
          // A known tab exists, but a requested id that is not in this snapshot
          // may be newer than the list (Show Terminal after an agent run). Keep
          // it; the missing-session effect re-lists once before any fallback.
          const saved = getUiState().terminalSessionId?.trim() ?? '';
          if (saved) return;
          setUiState({ terminalSessionId: plan.sessionId });
          return;
        }
        await createShell();
      })
      .catch((error: unknown) => {
        if (cancelled) return;
        const message = error instanceof Error ? error.message : String(error);
        setPtyNotice(`Terminal sessions unavailable: ${message}`);
        setUiState({ terminalTab: 'cards' });
      })
      .finally(() => {
        if (!cancelled) setPtyLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [open, createShell]);

  // A requested session can be newer than this list (an assistant run creates
  // one while the panel is open). Re-list once and merge instead of replacing the
  // requested id with the first tab; only fall back when the server says it is gone.
  useEffect(() => {
    if (!open || terminalTab !== 'pty') return;
    const wanted = terminalSessionId?.trim() ?? '';
    if (!wanted) {
      missingLookup.current = null;
      if (ptySessions.length > 0) setUiState({ terminalSessionId: ptySessions[0].id });
      return;
    }
    if (ptySessions.some((session) => session.id === wanted)) {
      missingLookup.current = null;
      return;
    }
    const lookup = missingLookup.current;
    if (lookup?.id === wanted) {
      // Pending: one fetch is already in flight. Failed: keep the id for a retry
      // on the next open; the server never said this session is gone.
      if (lookup.status !== 'checked') return;
      const next = ptySessions[0]?.id ?? null;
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
      .then((sessions) => {
        setPtySessions((current) => mergeTerminalSessions(current, sessions));
        if (missingLookup.current?.id === wanted) {
          missingLookup.current = { id: wanted, status: 'checked' };
        }
      })
      .catch(() => {
        if (missingLookup.current?.id === wanted) {
          missingLookup.current = { id: wanted, status: 'failed' };
        }
      });
  }, [open, terminalTab, terminalSessionId, ptySessions]);

  const handleSessionStatus = useCallback(
    (sessionId: string, status: TerminalStatus, exitCode: number | null) => {
      setPtySessions((current) =>
        current.map((session) =>
          session.id === sessionId &&
          (session.status !== status || session.exitCode !== exitCode)
            ? { ...session, status, exitCode }
            : session
        )
      );
    },
    []
  );

  const handleSessionGone = useCallback(
    (sessionId: string) => {
      const remaining = ptySessions.filter((session) => session.id !== sessionId);
      setPtySessions(remaining);
      if (terminalSessionId === sessionId) {
        const next = remaining[0] ?? null;
        setUiState({
          terminalSessionId: next?.id ?? null,
          terminalTab: next ? 'pty' : 'cards',
        });
      }
    },
    [ptySessions, terminalSessionId]
  );

  /** Stream notices only belong in the strip while their tab is selected. */
  const handleSessionNotice = useCallback((sessionId: string, notice: string | null) => {
    if (sessionId === getUiState().terminalSessionId) setPtyNotice(notice);
  }, []);

  const selectSession = useCallback((sessionId: string, focusOnActivate: boolean) => {
    setPtyNotice(null);
    setUiState({ terminalTab: 'pty', terminalSessionId: sessionId });
    if (!focusOnActivate) return;
    focusSeq.current += 1;
    setFocusRequest({ sessionId, seq: focusSeq.current });
  }, []);

  const selectCards = useCallback(() => {
    setPtyNotice(null);
    setUiState({ terminalTab: 'cards' });
  }, []);

  const closeSession = useCallback(
    async (sessionId: string) => {
      setPtyNotice(null);
      try {
        await deleteTerminalSession(sessionId);
      } catch (error) {
        if (!(error instanceof ApiError && error.status === 404)) {
          const message = error instanceof Error ? error.message : String(error);
          setPtyNotice(`Could not close the tab: ${message}`);
          return;
        }
      }
      const remaining = ptySessions.filter((session) => session.id !== sessionId);
      setPtySessions(remaining);
      if (terminalSessionId === sessionId) {
        const next = remaining[remaining.length - 1] ?? null;
        setUiState({
          terminalSessionId: next?.id ?? null,
          terminalTab: next ? 'pty' : 'cards',
        });
      }
    },
    [ptySessions, terminalSessionId]
  );

  // Never leave a process polling after the panel is torn down.
  useEffect(
    () => () => {
      const active = activeRun.current;
      if (!active) return;
      window.clearTimeout(active.timer);
      if (isDesktopShell()) {
        void desktopInvoke('terminal_cancel', { runId: active.runId }).catch(() => {
          // The app is closing; a missing run is harmless.
        });
      }
      activeRun.current = null;
    },
    []
  );

  useEffect(() => {
    if (open && !busy && terminalTab === 'cards') inputRef.current?.focus();
  }, [open, busy, terminalTab]);

  // Always return to the newest command after an entry changes, even when the
  // user had scrolled into older output. A second frame covers taller documents.
  // Switching back to Cards also re-snaps, so the latest run is visible.
  useLayoutEffect(() => {
    if (historyOpen) return;
    if (suppressAutoScroll.current) {
      suppressAutoScroll.current = false;
      return;
    }
    const element = logRef.current;
    if (!element) return;
    const snap = () => {
      element.scrollTop = element.scrollHeight;
    };
    snap();
    const frame = window.requestAnimationFrame(snap);
    return () => window.cancelAnimationFrame(frame);
  }, [entries, showRaw, historyOpen, open, maximized, terminalTab]);

  useEffect(() => {
    if (jumpTarget === null) return;
    const element = logRef.current?.querySelector<HTMLElement>(
      `[data-entry-id="${jumpTarget}"]`
    );
    if (element) element.scrollIntoView({ block: 'center' });
    setJumpTarget(null);
  }, [jumpTarget, historyOpen]);

  useEffect(() => {
    setSuggestionIndex(0);
  }, [value]);

  const pathContext = useMemo(() => pathCompletionContext(value), [value]);

  useEffect(() => {
    if (!pathContext || !isDesktopShell() || busy || historyOpen) {
      setPathSuggestions([]);
      return;
    }
    let cancelled = false;
    const timer = window.setTimeout(() => {
      void desktopInvoke<PathCompletion[]>('terminal_complete', {
        prefix: pathContext.prefix,
        cwd: sessionCwd,
      })
        .then((entries) => {
          if (cancelled) return;
          setPathSuggestions(
            pathContext.directoriesOnly ? entries.filter((entry) => entry.isDir) : entries
          );
        })
        .catch(() => {
          if (!cancelled) setPathSuggestions([]);
        });
    }, 120);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [pathContext, sessionCwd, busy, historyOpen]);

  const suggestions = useMemo<Suggestion[]>(() => {
    if (!value.trim() || busy || historyOpen) return [];
    const commands: Suggestion[] = suggestCommands(value, history, COMMON_COMMANDS).map(
      (command) => ({ value: command, label: command, detail: 'command' })
    );
    const paths: Suggestion[] = [];
    if (pathContext) {
      const head = value.slice(0, value.length - pathContext.prefix.length);
      for (const entry of pathSuggestions) {
        const suffix = pathContext.directoriesOnly && entry.isDir ? '/' : '';
        const completed = `${head}${quoteCompletion(entry.value + suffix)}`;
        paths.push({
          value: completed,
          label: completed,
          detail: entry.isDir ? 'folder' : 'file',
        });
      }
    }
    const seen = new Set<string>();
    return [...paths, ...commands]
      .filter((suggestion) => {
        if (seen.has(suggestion.value)) return false;
        seen.add(suggestion.value);
        return true;
      })
      .slice(0, 10);
  }, [busy, history, historyOpen, pathContext, pathSuggestions, value]);
  const suggestionsVisible = suggestions.length > 0 && suggestionsOpen;

  const commandEntries = useMemo(
    () => entries.filter((entry): entry is CommandEntry => entry.kind === 'command'),
    [entries]
  );

  const updateEntry = useCallback((id: number, patch: Partial<CommandEntry>) => {
    setEntries((current) =>
      current.map((entry) =>
        entry.kind === 'command' && entry.id === id ? { ...entry, ...patch } : entry
      )
    );
  }, []);

  const appendNotice = useCallback((tone: TerminalTone, text: string) => {
    setEntries((current) => [...current, { kind: 'notice', id: nextId.current++, tone, text }]);
  }, []);

  const appendHelp = useCallback(() => {
    setEntries((current) => [
      ...current,
      {
        kind: 'command',
        id: nextId.current++,
        command: 'help',
        prompt: promptFor(sessionCwd),
        status: 'ok',
        code: 0,
        durationMs: 0,
        document: HELP_DOCUMENT,
      },
    ]);
  }, [sessionCwd]);

  /** Appends a live chunk to the running row and its raw document. */
  const appendLive = useCallback((id: number, text: string) => {
    const clean = stripAnsi(text);
    if (!clean) return;
    setEntries((current) =>
      current.map((entry) => {
        if (entry.kind !== 'command' || entry.id !== id) return entry;
        const raw = `${entry.raw ?? ''}${clean}`;
        return {
          ...entry,
          raw,
          document: { version: 1, blocks: [{ kind: 'raw', text: raw }] },
        };
      })
    );
  }, []);

  /** Finalizes one run: format the accumulated text, set status, refresh if asked. */
  const finishRun = useCallback(
    async (active: ActiveRun, result: PollResult) => {
      window.clearTimeout(active.timer);
      if (activeRun.current?.runId === active.runId) activeRun.current = null;
      if (result.cwd) setSessionCwd(result.cwd);
      const cwd = result.cwd || sessionCwd;
      const durationMs = Math.round(Date.now() - active.startedAt);
      let document: TerminalDocument;
      if (result.code === 0 && /^cd(\s|$)/.test(active.command) && cwd) {
        document = {
          version: 1,
          blocks: [
            {
              kind: 'keyValue',
              title: 'Working directory',
              entries: [{ key: 'Path', value: cwd }],
            },
          ],
        };
      } else {
        document = formatTerminalOutput(active.text, {
          command: active.command,
          cwd,
          exitCode: result.code,
        });
        if (result.truncated) document = { ...document, truncated: true };
      }
      updateEntry(active.entryId, {
        status: result.code === 0 ? 'ok' : 'error',
        code: result.code,
        durationMs,
        raw: active.text,
        document,
      });
      setBusy(false);
      onActivity?.(null);
      if (result.invalidate) {
        appendNotice('info', 'fnscope changed the store; refreshing the workspace…');
        await onWorkspaceChanged();
      }
    },
    [appendNotice, onActivity, onWorkspaceChanged, sessionCwd, updateEntry]
  );

  /** Polls until the command reports done; only new text is appended. */
  const pollRun = useCallback(
    async (active: ActiveRun) => {
      try {
        const result = await desktopInvoke<PollResult>('terminal_poll', {
          runId: active.runId,
        });
        if (activeRun.current?.runId !== active.runId) return;
        const clean = stripAnsi(result.text);
        active.text += clean;
        if (clean) appendLive(active.entryId, clean);
        if (result.done) {
          await finishRun(active, result);
          return;
        }
        active.timer = window.setTimeout(() => void pollRun(active), 120);
      } catch (error) {
        if (activeRun.current?.runId !== active.runId) return;
        const message = error instanceof Error ? error.message : String(error);
        const note = `\n[terminal stream failed: ${message}]\n`;
        active.text += note;
        appendLive(active.entryId, note);
        await finishRun(active, {
          text: '',
          done: true,
          cwd: sessionCwd ?? '',
          code: -1,
          invalidate: false,
          truncated: false,
          cancelled: false,
          timedOut: false,
        });
      }
    },
    [appendLive, finishRun, sessionCwd]
  );

  /** Asks the desktop runner to stop the active command. */
  const stopRun = useCallback(() => {
    const active = activeRun.current;
    if (!active) return;
    void desktopInvoke('terminal_cancel', { runId: active.runId }).catch(() => {
      // The command may have finished between the click and the call.
    });
  }, []);

  const run = useCallback(
    async (override?: string) => {
      const command = (override ?? value).trim();
      if (!command || busy) return;
      setSuggestionsOpen(false);
      setHistoryOpen(false);
      setValue('');
      setUiState({
        terminalHistory: [...getUiState().terminalHistory, command].slice(-50),
      });
      setHistoryIndex(-1);

      if (command === 'clear' || command === 'cls') {
        setEntries([]);
        return;
      }
      if (command === 'help') {
        appendHelp();
        return;
      }

      const id = nextId.current++;
      const prompt = promptFor(sessionCwd);
      const startedAt = Date.now();
      const runId =
        typeof crypto !== 'undefined' && 'randomUUID' in crypto
          ? crypto.randomUUID()
          : `run-${startedAt}-${Math.random().toString(36).slice(2)}`;
      onActivity?.({ command, startedAt });
      setEntries((current) => [
        ...current,
        { kind: 'command', id, command, prompt, status: 'running' },
      ]);
      setBusy(true);
      const active: ActiveRun = {
        runId,
        entryId: id,
        timer: 0,
        startedAt,
        command,
        text: '',
      };
      activeRun.current = active;

      try {
        if (!isDesktopShell()) {
          updateEntry(id, {
            status: 'ok',
            code: 0,
            durationMs: 0,
            document: {
              version: 1,
              blocks: [
                {
                  kind: 'callout',
                  tone: 'info',
                  title: 'Desktop only',
                  text: 'The integrated terminal runs shell commands in the desktop app. Use the CLI in the browser lane.',
                },
              ],
            },
          });
          setBusy(false);
          onActivity?.(null);
          activeRun.current = null;
          return;
        }

        const started = await desktopInvoke<StartResult>('terminal_start', {
          command,
          cwd: sessionCwd,
          runId,
        });
        if (started.cwd) setSessionCwd(started.cwd);
        if (started.immediate) {
          active.text = stripAnsi(started.immediate.text);
          if (active.text) appendLive(id, active.text);
          await finishRun(active, started.immediate);
          return;
        }
        active.timer = window.setTimeout(() => void pollRun(active), 120);
      } catch (error) {
        const message = error instanceof Error ? error.message : String(error);
        active.text += `[could not start the command: ${message}]\n`;
        appendLive(id, active.text);
        await finishRun(active, {
          text: '',
          done: true,
          cwd: sessionCwd ?? '',
          code: -1,
          invalidate: false,
          truncated: false,
          cancelled: false,
          timedOut: false,
        });
      }
    },
    [
      appendHelp,
      appendLive,
      busy,
      finishRun,
      onActivity,
      pollRun,
      sessionCwd,
      updateEntry,
      value,
    ]
  );

  const acceptSuggestion = (suggestion: Suggestion) => {
    setValue('');
    setSuggestionsOpen(false);
    void run(suggestion.value);
  };

  const jumpToEntry = (id: number) => {
    suppressAutoScroll.current = true;
    setHistoryOpen(false);
    setJumpTarget(id);
  };

  const copyLog = () => {
    const text = commandEntries
      .map((entry) => `${entry.prompt} ${entry.command}\n${entry.raw ?? ''}`)
      .join('\n\n');
    void navigator.clipboard
      .writeText(text)
      .then(() => {
        setCopiedLog(true);
        window.setTimeout(() => setCopiedLog(false), 1200);
      })
      .catch(() => setCopiedLog(false));
  };

  const onKeyDown = (event: React.KeyboardEvent<HTMLInputElement>) => {
    if (suggestionsVisible) {
      if (event.key === 'ArrowDown') {
        event.preventDefault();
        setSuggestionIndex((current) => (current + 1) % suggestions.length);
        return;
      }
      if (event.key === 'ArrowUp') {
        event.preventDefault();
        setSuggestionIndex((current) =>
          current <= 0 ? suggestions.length - 1 : current - 1
        );
        return;
      }
      if (event.key === 'Tab') {
        event.preventDefault();
        setValue(suggestions[suggestionIndex].value);
        setSuggestionsOpen(false);
        return;
      }
      if (event.key === 'Escape') {
        event.preventDefault();
        event.stopPropagation();
        setSuggestionsOpen(false);
        return;
      }
    }

    if (event.key === 'Enter') {
      event.preventDefault();
      void run();
      return;
    }
    if (event.key === 'ArrowUp' && history.length) {
      event.preventDefault();
      setSuggestionsOpen(false);
      const next = historyIndex < 0 ? history.length - 1 : Math.max(0, historyIndex - 1);
      setHistoryIndex(next);
      setValue(history[next]);
      return;
    }
    if (event.key === 'ArrowDown' && history.length) {
      event.preventDefault();
      setSuggestionsOpen(false);
      const next = historyIndex < 0 ? -1 : Math.min(history.length - 1, historyIndex + 1);
      setHistoryIndex(next);
      setValue(next < 0 ? '' : history[next]);
      return;
    }
    if (event.ctrlKey && event.key.toLowerCase() === 'l') {
      event.preventDefault();
      setEntries([]);
      return;
    }
  };

  const startResize = (event: React.PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    resizeRef.current = { startY: event.clientY, startHeight: height };
    event.currentTarget.setPointerCapture(event.pointerId);
    event.preventDefault();
  };

  const moveResize = (event: React.PointerEvent<HTMLDivElement>) => {
    const resize = resizeRef.current;
    if (!resize) return;
    onHeightChange(resize.startHeight + resize.startY - event.clientY);
  };

  const endResize = (event: React.PointerEvent<HTMLDivElement>) => {
    resizeRef.current = null;
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
  };

  return (
    <section
      className="ws-terminal"
      data-open={open ? 'true' : 'false'}
      data-maximized={maximized ? 'true' : 'false'}
      aria-label="Integrated terminal"
      aria-hidden={!open}
      style={maximized ? undefined : { height }}
    >
      {!maximized ? (
        <div
          className="ws-terminal-resizer"
          role="separator"
          aria-orientation="horizontal"
          aria-label="Resize terminal"
          aria-valuemin={120}
          aria-valuemax={480}
          aria-valuenow={height}
          tabIndex={0}
          onPointerDown={startResize}
          onPointerMove={moveResize}
          onPointerUp={endResize}
          onPointerCancel={endResize}
          onKeyDown={(event) => {
            if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return;
            event.preventDefault();
            onHeightChange(height + (event.key === 'ArrowUp' ? 16 : -16));
          }}
        />
      ) : null}

      <div className="shrink-0 border-b border-line/70">
        <div className="flex items-center justify-between px-2.5 py-1">
        <div className="flex min-w-0 items-center gap-2">
          <TerminalIcon className="h-3.5 w-3.5 text-muted" aria-hidden="true" />
          <span className="text-[11px] font-semibold uppercase tracking-[0.14em] text-faint">
            Terminal
          </span>
          <span className="truncate font-mono text-[10.5px] text-faint" title={sessionCwd ?? cwd ?? undefined}>
            {sessionCwd || cwd ? shortCwd(sessionCwd ?? cwd ?? '') : 'workspace'}
          </span>
          {terminalTab === 'cards' && busy ? (
            <span className="flex items-center gap-1">
              <span className="text-[10.5px] text-accent">running…</span>
              <button
                type="button"
                onClick={stopRun}
                title="Stop the running command"
                aria-label="Stop command"
                className="grid h-5 w-5 place-items-center text-muted transition-colors hover:bg-raised hover:text-err focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
              >
                <Square className="h-3 w-3" aria-hidden="true" />
              </button>
            </span>
          ) : null}
        </div>
        <div className="flex items-center gap-0.5">
          <button
            type="button"
            aria-pressed={maximized}
            onClick={() => setUiState({ terminalMaximized: !maximized })}
            title={maximized ? 'Restore terminal size' : 'Maximize terminal'}
            aria-label={maximized ? 'Restore terminal size' : 'Maximize terminal'}
            className="grid h-6 w-6 place-items-center text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            {maximized ? (
              <Minimize2 className="h-3 w-3" aria-hidden="true" />
            ) : (
              <Maximize2 className="h-3 w-3" aria-hidden="true" />
            )}
          </button>
          {terminalTab === 'cards' ? (
            <>
          <button
            type="button"
            aria-pressed={historyOpen}
            onClick={() => setHistoryOpen((current) => !current)}
            title="View all commands"
            className={`flex h-6 items-center gap-1 px-1.5 text-[10px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
              historyOpen ? 'bg-active text-ink' : 'text-muted hover:bg-raised hover:text-ink'
            }`}
          >
            <History className="h-3 w-3" aria-hidden="true" />
            History
          </button>
          <button
            type="button"
            aria-pressed={showRaw}
            onClick={() => setShowRaw((current) => !current)}
            title={showRaw ? 'Show formatted output' : 'Show raw output'}
            className={`flex h-6 items-center gap-1 px-1.5 text-[10px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
              showRaw ? 'bg-active text-ink' : 'text-muted hover:bg-raised hover:text-ink'
            }`}
          >
            <Eye className="h-3 w-3" aria-hidden="true" />
            Raw
          </button>
          <button
            type="button"
            onClick={() => setEntries([])}
            title="Clear terminal (or type clear)"
            aria-label="Clear terminal"
            className="grid h-6 w-6 place-items-center text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            <Trash2 className="h-3 w-3" aria-hidden="true" />
          </button>
            </>
          ) : null}
          {onFloat ? (
            <button
              type="button"
              onClick={onFloat}
              title="Float the terminal over the canvas"
              aria-label="Float terminal"
              data-terminal-float
              className="grid h-6 w-6 place-items-center text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
            >
              <PictureInPicture2 className="h-3 w-3" aria-hidden="true" />
            </button>
          ) : null}
          {canPopOut && onPopOut ? (
            <button
              type="button"
              onClick={onPopOut}
              title="Pop out to a native window"
              aria-label="Pop out terminal to a native window"
              data-terminal-popout
              className="grid h-6 w-6 place-items-center text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
            >
              <ExternalLink className="h-3 w-3" aria-hidden="true" />
            </button>
          ) : null}
          <button
            type="button"
            onClick={onClose}
            title="Close terminal (Ctrl+J)"
            aria-label="Close terminal"
            className="grid h-6 w-6 place-items-center text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            <X className="h-3 w-3" aria-hidden="true" />
          </button>
        </div>
        </div>
        <TerminalTabs
          tab={terminalTab}
          sessions={ptySessions}
          sessionId={terminalSessionId}
          notice={ptyNotice}
          busy={ptyLoading}
          onSelectCards={selectCards}
          onSelectSession={selectSession}
          onCreate={() => void createShell()}
          onClose={(sessionId) => void closeSession(sessionId)}
        />
      </div>

      <div
        id={panelDomId(CARDS_TAB_KEY)}
        role="tabpanel"
        aria-labelledby={tabDomId(CARDS_TAB_KEY)}
        className={`flex min-h-0 flex-1 flex-col ${
          terminalTab === 'cards' ? '' : 'hidden'
        }`}
      >
      <div className="relative order-2 flex shrink-0 items-center gap-1.5 border-t border-line/70 bg-bg/40 px-2.5 py-1.5">
        <span className="shrink-0 font-mono text-[12px] text-accent">{promptFor(sessionCwd)}</span>
        <input
          ref={inputRef}
          value={value}
          onChange={(event) => {
            setValue(event.target.value);
            setSuggestionsOpen(true);
            setHistoryIndex(-1);
          }}
          onKeyDown={onKeyDown}
          onFocus={() => setSuggestionsOpen(true)}
          onBlur={() => {
            window.setTimeout(() => setSuggestionsOpen(false), 120);
          }}
          aria-busy={busy}
          spellCheck={false}
          autoComplete="off"
          role="combobox"
          aria-expanded={suggestionsVisible}
          aria-controls="terminal-suggestions"
          aria-autocomplete="list"
          aria-activedescendant={
            suggestionsVisible ? `terminal-suggestion-${suggestionIndex}` : undefined
          }
          aria-label="Terminal command"
          className="min-w-0 flex-1 bg-transparent font-mono text-[12px] text-ink outline-none placeholder:text-faint"
          placeholder="Type a command, then Enter"
        />

        {suggestionsVisible ? (
          <div
            id="terminal-suggestions"
            role="listbox"
            aria-label="Command suggestions"
            className="absolute bottom-full left-2.5 right-2.5 z-30 mb-1 max-h-56 overflow-y-auto border border-line-strong bg-panel shadow-xl"
          >
            {suggestions.map((suggestion, index) => (
              <button
                key={suggestion.value}
                id={`terminal-suggestion-${index}`}
                type="button"
                role="option"
                aria-selected={index === suggestionIndex}
                onMouseDown={(event) => event.preventDefault()}
                onClick={() => acceptSuggestion(suggestion)}
                onMouseEnter={() => setSuggestionIndex(index)}
                className={`flex w-full items-center justify-between gap-2 px-2 py-1 text-left font-mono text-[11.5px] transition-colors ${
                  index === suggestionIndex ? 'bg-active text-ink' : 'text-muted hover:bg-raised hover:text-ink'
                }`}
              >
                <span className="truncate">{suggestion.label}</span>
                <span className="shrink-0 text-[9px] uppercase tracking-[0.1em] text-faint">
                  {index === suggestionIndex ? 'Tab' : suggestion.detail}
                </span>
              </button>
            ))}
          </div>
        ) : null}
      </div>

      <div
        ref={logRef}
        role="log"
        aria-live="polite"
        aria-label="Terminal output"
        className="ws-terminal-log order-1 min-h-0 flex-1 overflow-y-auto overscroll-contain px-2.5 py-2"
      >
        {historyOpen ? (
          <div className="flex h-full min-h-0 flex-col">
            <div className="mb-2 flex shrink-0 items-center justify-between gap-2 border-b border-line/60 pb-1.5">
              <span className="font-mono text-[10px] uppercase tracking-[0.12em] text-faint">
                Command history · {commandEntries.length}
              </span>
              <div className="flex items-center gap-1">
                <button
                  type="button"
                  onClick={copyLog}
                  className="px-1.5 py-0.5 font-mono text-[10px] text-muted transition-colors hover:bg-raised hover:text-ink"
                >
                  {copiedLog ? 'Copied' : 'Copy log'}
                </button>
                <button
                  type="button"
                  onClick={() => setHistoryOpen(false)}
                  className="px-1.5 py-0.5 font-mono text-[10px] text-muted transition-colors hover:bg-raised hover:text-ink"
                >
                  Back to output
                </button>
              </div>
            </div>
            <div className="min-h-0 flex-1 overflow-y-auto">
              {commandEntries.length === 0 ? (
                <p className="font-mono text-[11px] text-muted">No commands have run yet.</p>
              ) : (
                commandEntries
                  .slice()
                  .reverse()
                  .map((entry) => (
                    <button
                      key={entry.id}
                      type="button"
                      onClick={() => jumpToEntry(entry.id)}
                      className="flex w-full min-w-0 items-center gap-2 border-b border-line/40 px-1 py-1 text-left font-mono text-[11px] transition-colors last:border-b-0 hover:bg-raised"
                    >
                      <span className="shrink-0 text-faint">{entry.prompt}</span>
                      <span className="min-w-0 flex-1 truncate text-ink">{entry.command}</span>
                      <span
                        className={`shrink-0 text-[9px] uppercase tracking-[0.1em] ${
                          entry.status === 'running'
                            ? 'text-accent'
                            : entry.status === 'ok'
                              ? 'text-ok'
                              : 'text-err'
                        }`}
                      >
                        {entry.status === 'running' ? 'running' : entry.status === 'ok' ? 'done' : 'failed'}
                      </span>
                      {entry.durationMs !== undefined ? (
                        <span className="shrink-0 text-faint">{entry.durationMs} ms</span>
                      ) : null}
                    </button>
                  ))
              )}
            </div>
          </div>
        ) : entries.length === 0 ? (
          <div className="border border-line/70 bg-raised/30 px-2.5 py-2">
            <p className="font-mono text-[11.5px] text-muted">
              Commands run in the active workspace. Output is parsed into readable blocks; the
              <span className="mx-1 text-ink">Raw</span>
              toggle shows the exact text.
            </p>
            <p className="mt-1 font-mono text-[10.5px] text-faint">
              Try <span className="text-ink">ls</span>, <span className="text-ink">git status</span>,
              <span className="mx-1 text-ink">fnscope scan .</span> or a JSON command.
            </p>
          </div>
        ) : (
          entries.map((entry) =>
            entry.kind === 'notice' ? (
              <div
                key={entry.id}
                className={`my-1 border-l-2 px-2 py-1 font-mono text-[11px] ${NOTICE_BORDER[entry.tone]} ${
                  entry.tone === 'err' ? 'text-err' : entry.tone === 'ok' ? 'text-ok' : 'text-muted'
                }`}
              >
                {entry.text}
              </div>
            ) : (
              <article
                key={entry.id}
                data-entry-id={entry.id}
                className="border-b border-line/60 py-2 first:pt-0 last:border-b-0"
              >
                <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-0.5">
                  <span className="font-mono text-[11.5px] text-accent">{entry.prompt}</span>
                  <span className="min-w-0 break-all font-mono text-[12px] text-ink">{entry.command}</span>
                  <span
                    className={`shrink-0 font-mono text-[9.5px] uppercase tracking-[0.1em] ${
                      entry.status === 'running'
                        ? 'text-accent'
                        : entry.status === 'ok'
                          ? 'text-ok'
                          : 'text-err'
                    }`}
                  >
                    {entry.status === 'running'
                      ? 'running'
                      : entry.status === 'ok'
                        ? 'done'
                        : `exit ${entry.code ?? '?'}`}
                  </span>
                  {entry.durationMs !== undefined ? (
                    <span className="shrink-0 font-mono text-[9.5px] text-faint">{entry.durationMs} ms</span>
                  ) : null}
                </div>
                <div className="mt-1.5">
                  {entry.status === 'running' ? (
                    entry.raw ? (
                      <pre className="max-h-[320px] overflow-auto border border-line/80 bg-bg/60 p-2 font-mono text-[11.5px] leading-5 text-muted">
                        {entry.raw}
                        <span className="animate-pulse text-accent">▌</span>
                      </pre>
                    ) : (
                      <p className="font-mono text-[11px] text-faint">Starting the command…</p>
                    )
                  ) : showRaw && entry.raw ? (
                    <pre className="max-h-[320px] overflow-auto border border-line/80 bg-bg/60 p-2 font-mono text-[11.5px] leading-5 text-muted">
                      {entry.raw}
                    </pre>
                  ) : entry.document ? (
                    <RenderDocument document={entry.document} />
                  ) : null}
                </div>
              </article>
            )
          )
        )}
      </div>
      </div>

      <div
        className={`relative min-h-0 flex-1 ${
          terminalTab === 'pty' ? '' : 'hidden'
        }`}
        aria-label="Interactive terminal sessions"
      >
        {ptySessions.length === 0 ? (
          <div className="grid h-full place-items-center px-3 text-center">
            <p className="font-mono text-[11px] text-muted">
              {ptyLoading
                ? 'Starting a terminal…'
                : ptyNotice ?? 'No terminal is running. Use + to start one.'}
            </p>
          </div>
        ) : (
          ptySessions.map((session) => {
            const selected = terminalSessionId === session.id;
            return (
              <div
                key={session.id}
                id={panelDomId(session.id)}
                role="tabpanel"
                aria-labelledby={tabDomId(session.id)}
                className={selected ? 'absolute inset-0' : 'hidden'}
                data-active={selected ? 'true' : 'false'}
              >
                <PtyTerminal
                  session={session}
                  active={open && terminalTab === 'pty' && selected}
                  focusRequest={
                    focusRequest?.sessionId === session.id ? focusRequest.seq : null
                  }
                  theme={uiState.theme}
                  onStatus={handleSessionStatus}
                  onGone={handleSessionGone}
                  onNotice={handleSessionNotice}
                />
              </div>
            );
          })
        )}
      </div>
    </section>
  );
}
