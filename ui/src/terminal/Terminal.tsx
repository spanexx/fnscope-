import React, { useCallback, useEffect, useRef, useState } from 'react';
import { Eye, Terminal as TerminalIcon, Trash2, X } from 'lucide-react';
import { desktopInvoke, isDesktopShell } from '../lib/desktop';
import { promptFor, shortCwd } from '../lib/terminal';
import type { TerminalDocument, TerminalTone } from './document';
import RenderDocument from './RenderDocument';
import { formatTerminalOutput } from './registry';

/** Shape returned by the Rust `terminal_run` command. */
interface TerminalResult {
  output: string;
  cwd: string;
  code: number;
  invalidate: boolean;
  truncated?: boolean;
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

export interface TerminalProps {
  open: boolean;
  height: number;
  /** Absolute directory chosen by Open folder; null lets the shell use its cwd. */
  cwd: string | null;
  onClose: () => void;
  onHeightChange: (height: number) => void;
  /** Called after a successful fnscope scan/open so the workspace can reload. */
  onWorkspaceChanged: () => void | Promise<void>;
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

/**
 * Floating command dock. The panel itself never changes the canvas layout; the
 * typing line sits at the top and formatted output scrolls underneath. One
 * command runs per Enter through the platform shell.
 */
export default function Terminal({
  open,
  height,
  cwd,
  onClose,
  onHeightChange,
  onWorkspaceChanged,
}: TerminalProps) {
  const [entries, setEntries] = useState<TerminalEntry[]>([]);
  const [sessionCwd, setSessionCwd] = useState<string | null>(cwd);
  const [value, setValue] = useState('');
  const [history, setHistory] = useState<string[]>([]);
  const [historyIndex, setHistoryIndex] = useState(-1);
  const [busy, setBusy] = useState(false);
  const [showRaw, setShowRaw] = useState(false);
  const logRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const resizeRef = useRef<{ startY: number; startHeight: number } | null>(null);
  const nextId = useRef(1);

  useEffect(() => {
    if (cwd) setSessionCwd(cwd);
  }, [cwd]);

  useEffect(() => {
    if (open) inputRef.current?.focus();
  }, [open]);

  useEffect(() => {
    const element = logRef.current;
    if (element) element.scrollTop = element.scrollHeight;
  }, [entries, showRaw]);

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

  const run = useCallback(async () => {
    const command = value.trim();
    if (!command || busy) return;
    const id = nextId.current++;
    const prompt = promptFor(sessionCwd);
    setEntries((current) => [
      ...current,
      { kind: 'command', id, command, prompt, status: 'running' },
    ]);
    setHistory((current) => [...current, command]);
    setHistoryIndex(-1);
    setValue('');
    setBusy(true);
    const started = performance.now();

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
        return;
      }

      const result = await desktopInvoke<TerminalResult>('terminal_run', {
        command,
        cwd: sessionCwd,
      });
      if (result.cwd) setSessionCwd(result.cwd);
      const durationMs = Math.round(performance.now() - started);
      let document: TerminalDocument;
      if (result.code === 0 && /^cd(\s|$)/.test(command) && result.cwd) {
        document = {
          version: 1,
          blocks: [
            {
              kind: 'keyValue',
              title: 'Working directory',
              entries: [{ key: 'Path', value: result.cwd }],
            },
          ],
        };
      } else {
        document = formatTerminalOutput(result.output, {
          command,
          cwd: result.cwd || sessionCwd,
          exitCode: result.code,
        });
        if (result.truncated) document = { ...document, truncated: true };
      }
      updateEntry(id, {
        status: result.code === 0 ? 'ok' : 'error',
        code: result.code,
        durationMs,
        raw: result.output,
        document,
      });
      if (result.invalidate) {
        appendNotice('info', 'fnscope changed the store; refreshing the workspace…');
        await onWorkspaceChanged();
      }
    } catch (error) {
      updateEntry(id, {
        status: 'error',
        code: -1,
        durationMs: Math.round(performance.now() - started),
        document: {
          version: 1,
          blocks: [
            {
              kind: 'callout',
              tone: 'err',
              title: 'Command failed',
              text: error instanceof Error ? error.message : String(error),
            },
          ],
        },
      });
    } finally {
      setBusy(false);
      inputRef.current?.focus();
    }
  }, [appendNotice, busy, onWorkspaceChanged, sessionCwd, updateEntry, value]);

  const onKeyDown = (event: React.KeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'Enter') {
      event.preventDefault();
      void run();
      return;
    }
    if (event.key === 'ArrowUp' && history.length) {
      event.preventDefault();
      const next = historyIndex < 0 ? history.length - 1 : Math.max(0, historyIndex - 1);
      setHistoryIndex(next);
      setValue(history[next]);
      return;
    }
    if (event.key === 'ArrowDown' && history.length) {
      event.preventDefault();
      const next = historyIndex < 0 ? -1 : Math.min(history.length - 1, historyIndex + 1);
      setHistoryIndex(next);
      setValue(next < 0 ? '' : history[next]);
      return;
    }
    if (event.ctrlKey && event.key.toLowerCase() === 'l') {
      event.preventDefault();
      setEntries([]);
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
      aria-label="Integrated terminal"
      aria-hidden={!open}
      style={{ height }}
    >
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

      <div className="flex shrink-0 items-center justify-between border-b border-line/70 px-2.5 py-1">
        <div className="flex min-w-0 items-center gap-2">
          <TerminalIcon className="h-3.5 w-3.5 text-muted" aria-hidden="true" />
          <span className="text-[11px] font-semibold uppercase tracking-[0.14em] text-faint">
            Terminal
          </span>
          <span className="truncate font-mono text-[10.5px] text-faint" title={sessionCwd ?? cwd ?? undefined}>
            {sessionCwd || cwd ? shortCwd(sessionCwd ?? cwd ?? '') : 'workspace'}
          </span>
          {busy ? <span className="text-[10.5px] text-accent">running…</span> : null}
        </div>
        <div className="flex items-center gap-0.5">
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
            title="Clear terminal"
            aria-label="Clear terminal"
            className="grid h-6 w-6 place-items-center text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            <Trash2 className="h-3 w-3" aria-hidden="true" />
          </button>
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

      <div className="flex shrink-0 items-center gap-1.5 border-b border-line/70 bg-bg/40 px-2.5 py-1.5">
        <span className="shrink-0 font-mono text-[12px] text-accent">{promptFor(sessionCwd)}</span>
        <input
          ref={inputRef}
          value={value}
          onChange={(event) => setValue(event.target.value)}
          onKeyDown={onKeyDown}
          disabled={busy}
          spellCheck={false}
          autoComplete="off"
          aria-label="Terminal command"
          className="min-w-0 flex-1 bg-transparent font-mono text-[12px] text-ink outline-none placeholder:text-faint disabled:opacity-60"
          placeholder={busy ? 'Waiting for the command to finish…' : 'Type a command, then Enter'}
        />
      </div>

      <div
        ref={logRef}
        role="log"
        aria-live="polite"
        aria-label="Terminal output"
        className="ws-terminal-log min-h-0 flex-1 overflow-y-auto overscroll-contain px-2.5 py-2"
      >
        {entries.length === 0 ? (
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
        ) : null}

        {entries.map((entry) =>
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
            <article key={entry.id} className="border-b border-line/60 py-2 first:pt-0 last:border-b-0">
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
                  <p className="font-mono text-[11px] text-faint">Waiting for the command…</p>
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
        )}
      </div>
    </section>
  );
}
