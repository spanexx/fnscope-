import React, { useEffect, useState } from 'react';
import { fetchTerminalOutput, listTerminalSessions } from '../api';
import { findLiveShellSession } from './liveShell';

/** Live tail poll cadence while a shell row is still running. */
export const SHELL_LIVE_POLL_MS = 400;

/**
 * Final shell output plus, while the step is working, a quiet live tail read
 * from the shared terminal session. The terminal socket stays alive even when
 * the dock is closed, so the user sees progress without the assistant stealing
 * focus or opening panels on its own.
 */
export function ShellOutputBlock({
  working,
  show,
  command,
  output,
  onShowTerminal,
}: {
  working: boolean;
  show: boolean;
  command: string;
  output: string;
  onShowTerminal: (sessionId: string) => void;
}) {
  return (
    <>
      {working ? (
        <LiveShellTail command={command} active onShowTerminal={onShowTerminal} />
      ) : null}
      {show ? (
        <pre
          data-shell-output
          className="mt-1 max-h-56 overflow-auto overscroll-contain whitespace-pre-wrap break-words border-l border-line/70 pl-3 font-mono text-[11px] leading-4 text-faint"
        >
          {output}
        </pre>
      ) : null}
    </>
  );
}

/** Quiet Running pill for a background or timed-out shell whose process is still live. */
export function ShellRunningPill({ working }: { working: boolean }) {
  if (working) return null;
  return (
    <span
      data-shell-running
      className="shrink-0 rounded border border-accent/40 bg-accent/10 px-1.5 py-0.5 font-mono text-[10px] font-semibold text-accent"
    >
      Running
    </span>
  );
}

/** Best-effort live tail for one working shell step. */
export default function LiveShellTail({
  command,
  active,
  onShowTerminal,
}: {
  command: string;
  active: boolean;
  onShowTerminal: (sessionId: string) => void;
}) {
  const [sessionId, setSessionId] = useState('');
  const [text, setText] = useState('');

  useEffect(() => {
    const trimmed = command.trim();
    if (!active || !trimmed) {
      setSessionId('');
      setText('');
      return;
    }
    let cancelled = false;
    let timer: number | null = null;
    let known = '';
    const tick = async () => {
      try {
        if (!known) {
          const sessions = await listTerminalSessions();
          if (cancelled) return;
          const match = findLiveShellSession(sessions, trimmed);
          if (match) {
            known = match;
            setSessionId(match);
          }
        }
        if (known) {
          const output = await fetchTerminalOutput(known, 100);
          if (cancelled) return;
          setText(output.text);
        }
      } catch {
        // The final observation still renders; a live-tail miss is not an error.
      }
      if (!cancelled) {
        timer = window.setTimeout(() => void tick(), SHELL_LIVE_POLL_MS);
      }
    };
    void tick();
    return () => {
      cancelled = true;
      if (timer !== null) window.clearTimeout(timer);
    };
  }, [active, command]);

  if (!sessionId || !text.trim()) return null;
  return (
    <div data-shell-live-block={sessionId} className="mt-1">
      <pre
        data-shell-live-output
        className="max-h-40 overflow-auto overscroll-contain whitespace-pre-wrap break-words border-l border-accent/50 pl-3 font-mono text-[11px] leading-4 text-muted"
      >
        {text}
      </pre>
      <button
        type="button"
        data-shell-live-open
        onClick={() => onShowTerminal(sessionId)}
        className="mt-0.5 inline-flex items-center gap-1 rounded px-1 py-0.5 text-[10.5px] text-faint transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
      >
        Open in terminal
      </button>
    </div>
  );
}
