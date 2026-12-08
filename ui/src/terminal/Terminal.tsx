import React, { useCallback, useEffect, useRef, useState } from 'react';
import { Terminal as TerminalIcon, Trash2, X } from 'lucide-react';
import { desktopInvoke, isDesktopShell } from '../lib/desktop';
import { promptFor, shortCwd } from '../lib/terminal';

/** Shape returned by the Rust `terminal_run` command. */
interface TerminalResult {
  output: string;
  cwd: string;
  code: number;
  invalidate: boolean;
}

interface TerminalLine {
  kind: 'input' | 'output' | 'error' | 'info';
  text: string;
}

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

/**
 * Bottom command runner. It is deliberately one command per Enter: the backend
 * captures the output, so a long command shows a running state instead of a
 * partial stream. A simple `cd` updates the session directory.
 */
export default function Terminal({
  open,
  height,
  cwd,
  onClose,
  onHeightChange,
  onWorkspaceChanged,
}: TerminalProps) {
  const [lines, setLines] = useState<TerminalLine[]>([
    { kind: 'info', text: 'Integrated terminal. Commands run in the active workspace; Ctrl+J toggles this panel.' },
  ]);
  const [sessionCwd, setSessionCwd] = useState<string | null>(cwd);
  const [value, setValue] = useState('');
  const [history, setHistory] = useState<string[]>([]);
  const [historyIndex, setHistoryIndex] = useState(-1);
  const [busy, setBusy] = useState(false);
  const logRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const resizeRef = useRef<{ startY: number; startHeight: number } | null>(null);

  useEffect(() => {
    if (cwd) setSessionCwd(cwd);
  }, [cwd]);

  useEffect(() => {
    if (open) inputRef.current?.focus();
  }, [open]);

  useEffect(() => {
    const element = logRef.current;
    if (element) element.scrollTop = element.scrollHeight;
  }, [lines]);

  const append = useCallback((kind: TerminalLine['kind'], text: string) => {
    if (!text) return;
    setLines((current) => [...current, { kind, text }]);
  }, []);

  const run = useCallback(async () => {
    const command = value.trim();
    if (!command || busy) return;
    setHistory((current) => [...current, command]);
    setHistoryIndex(-1);
    setValue('');
    append('input', `${promptFor(sessionCwd)} ${command}`);
    if (command === 'clear' || command === 'cls') {
      setLines([]);
      return;
    }
    setBusy(true);
    try {
      if (!isDesktopShell()) {
        append('info', 'The integrated terminal runs shell commands in the desktop app. Use the CLI in the browser lane.');
        return;
      }
      const result = await desktopInvoke<TerminalResult>('terminal_run', {
        command,
        cwd: sessionCwd,
      });
      if (result.cwd) setSessionCwd(result.cwd);
      if (result.output) {
        append(result.code === 0 ? 'output' : 'error', result.output);
      }
      if (result.invalidate) {
        append('info', 'fnscope changed the store; refreshing the workspace…');
        await onWorkspaceChanged();
      }
    } catch (error) {
      append('error', error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
      inputRef.current?.focus();
    }
  }, [append, busy, onWorkspaceChanged, sessionCwd, value]);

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
      setLines([]);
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
          <span className="truncate font-mono text-[10.5px] text-faint" title={sessionCwd ?? undefined}>
            {sessionCwd ? shortCwd(sessionCwd) : 'workspace'}
          </span>
          {busy ? <span className="text-[10.5px] text-accent">running…</span> : null}
        </div>
        <div className="flex items-center gap-0.5">
          <button
            type="button"
            onClick={() => setLines([])}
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

      <div
        ref={logRef}
        role="log"
        aria-live="polite"
        aria-label="Terminal output"
        className="ws-terminal-log min-h-0 flex-1 overflow-y-auto overscroll-contain px-2.5 py-1.5 font-mono text-[12px] leading-5"
      >
        {lines.map((line, index) => (
          <div
            key={`${index}\u0000${line.kind}`}
            className={
              line.kind === 'input'
                ? 'whitespace-pre-wrap break-words text-ink'
                : line.kind === 'error'
                  ? 'whitespace-pre-wrap break-words text-err'
                  : line.kind === 'info'
                    ? 'whitespace-pre-wrap break-words text-faint'
                    : 'whitespace-pre-wrap break-words text-muted'
            }
          >
            {line.text}
          </div>
        ))}
      </div>

      <div className="flex shrink-0 items-center gap-1.5 border-t border-line/70 px-2.5 py-1.5">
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
    </section>
  );
}
