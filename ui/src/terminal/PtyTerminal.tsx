import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { FitAddon } from '@xterm/addon-fit';
import { Terminal as Xterm, type ITheme } from '@xterm/xterm';
import {
  ApiError,
  fetchTerminalOutput,
  resizeTerminalSession,
  subscribeTerminalSession,
  writeTerminalInput,
} from '../api';
import type { TerminalOutput, TerminalSessionView, TerminalStatus, ThemeName } from '../types/index';
import { shouldFocusActivation } from './tabs';
import { createTakeoverGate, reportTakeover } from './takeover';

export interface PtyTerminalProps {
  session: TerminalSessionView;
  /** True only when this tab is visible; hidden tabs are never measured. */
  active: boolean;
  /** Detached windows focus the xterm whenever the window regains activation. */
  focusOnActivate?: boolean;
  /** Sequence of a direct tab selection; a programmatic selection passes null. */
  focusRequest?: number | null;
  theme: ThemeName;
  onStatus?: (sessionId: string, status: TerminalStatus, exitCode: number | null) => void;
  /** Removes the tab when the server no longer knows the session. */
  onGone?: (sessionId: string) => void;
  /** Visible notice for the tab strip; null clears it after a recovery. */
  onNotice?: (sessionId: string, notice: string | null) => void;
}

/** Concrete xterm palettes; canvas cannot resolve the CSS custom properties. */
const XTERM_THEMES: Record<ThemeName, ITheme> = {
  paper: {
    background: '#fffdf8',
    foreground: '#1b1a17',
    cursor: '#b23a1e',
    cursorAccent: '#fffdf8',
    selectionBackground: 'rgba(178, 58, 30, 0.22)',
  },
  graphite: {
    background: '#201d19',
    foreground: '#ede8de',
    cursor: '#e08a3c',
    cursorAccent: '#201d19',
    selectionBackground: 'rgba(224, 138, 60, 0.28)',
  },
};

/** The stored tail is plain text; xterm needs CR before every LF. */
function seedTerminalText(text: string): string {
  return text.replace(/\r\n/g, '\n').replace(/\r/g, '\n').replace(/\n/g, '\r\n');
}

/**
 * One xterm instance bound to one server PTY. It stays mounted while hidden so
 * scrollback survives tab switches, but fitting is gated on real visibility.
 */
export default function PtyTerminal({
  session,
  active,
  focusOnActivate = false,
  focusRequest = null,
  theme,
  onStatus,
  onGone,
  onNotice,
}: PtyTerminalProps) {
  const hostRef = useRef<HTMLDivElement>(null);
  const termRef = useRef<Xterm | null>(null);
  const fitRef = useRef<FitAddon | null>(null);
  const activeRef = useRef(active);
  const callbacksRef = useRef({ onStatus, onGone, onNotice });
  const lastSizeRef = useRef<{ rows: number; cols: number } | null>(null);
  const consumedFocusRef = useRef<number | null>(null);
  const goneRef = useRef(false);
  const retryRef = useRef<(() => void) | null>(null);
  const streamControlRef = useRef<{ activate: () => void; deactivate: () => void } | null>(
    null
  );
  const [connectionLost, setConnectionLost] = useState<string | null>(null);
  const [retryable, setRetryable] = useState(false);

  activeRef.current = active;
  callbacksRef.current = { onStatus, onGone, onNotice };

  /** Fits only a visible host; a hidden tab must never collapse to zero rows. */
  const fitVisible = useCallback(() => {
    const host = hostRef.current;
    const term = termRef.current;
    const fit = fitRef.current;
    if (!host || !term || !fit || !activeRef.current) return;
    if (host.clientWidth < 24 || host.clientHeight < 24) return;
    try {
      fit.fit();
    } catch {
      // A transient zero-size layout is not a terminal error.
    }
  }, []);

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;

    const term = new Xterm({
      convertEol: false,
      cursorBlink: true,
      screenReaderMode: true,
      fontFamily:
        "'IBM Plex Mono', ui-monospace, SFMono-Regular, Menlo, Consolas, monospace",
      fontSize: 12,
      lineHeight: 1.15,
      scrollback: 5000,
      theme: XTERM_THEMES[theme],
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(host);
    termRef.current = term;
    fitRef.current = fit;
    lastSizeRef.current = null;
    goneRef.current = false;
    setConnectionLost(null);
    setRetryable(false);

    const takeover = createTakeoverGate(session.owner);
    let disposed = false;
    let source: EventSource | null = null;
    let reconnectTimer: number | null = null;
    let retries = 0;
    let recovering = false;
    let lastTail = '';

    const clearReconnect = () => {
      if (reconnectTimer !== null) {
        window.clearTimeout(reconnectTimer);
        reconnectTimer = null;
      }
    };

    const closeStream = () => {
      source?.close();
      source = null;
    };

    const notify = (text: string | null, canRetry = false) => {
      if (disposed) return;
      setConnectionLost(text);
      setRetryable(text !== null && canRetry);
      callbacksRef.current.onNotice?.(session.id, text);
    };

    const markGone = () => {
      if (goneRef.current) return;
      goneRef.current = true;
      clearReconnect();
      closeStream();
      callbacksRef.current.onGone?.(session.id);
    };

    /** Replaces the screen with the stored tail; used for seeding and recovery. */
    const writeOutputTail = (output: TerminalOutput) => {
      lastTail = output.text;
      term.reset();
      if (output.text) term.write(seedTerminalText(output.text));
      callbacksRef.current.onStatus?.(session.id, output.status, output.exitCode);
    };

    /** Fetches the tail; a 404 proves the session is gone and removes the tab. */
    const reseed = async (): Promise<boolean> => {
      try {
        const output = await fetchTerminalOutput(session.id, 200);
        if (disposed || goneRef.current) return false;
        writeOutputTail(output);
        return true;
      } catch (error) {
        if (disposed) return false;
        if (error instanceof ApiError && error.status === 404) {
          markGone();
          return false;
        }
        notify('Could not reload the terminal output after a stream gap.');
        return false;
      }
    };

    const openStream = () => {
      if (disposed || goneRef.current) return;
      closeStream();
      const next = subscribeTerminalSession(session.id, {
        onOutput: (bytes) => {
          if (!disposed) term.write(bytes);
        },
        onStatus: (status, exitCode) => {
          if (!disposed) callbacksRef.current.onStatus?.(session.id, status, exitCode);
        },
        onGap: (missed) => {
          if (disposed || goneRef.current) return;
          notify(`Output stream lagged (${missed} events); reloading the latest screen.`);
          void reseed().then((ok) => {
            if (ok && !disposed) notify(null);
          });
        },
      });
      next.onopen = () => {
        if (disposed) return;
        retries = 0;
        notify(null);
      };
      next.onerror = () => {
        if (disposed || goneRef.current) return;
        if (source === next) {
          next.close();
          source = null;
        }
        void recover();
      };
      source = next;
    };

    /**
     * One bounded reconnect after a stream error. A 404 on the liveness read
     * means the server forgot or deleted the session, so the tab must go.
     */
    const recover = async () => {
      if (disposed || goneRef.current || recovering) return;
      recovering = true;
      try {
        try {
          await fetchTerminalOutput(session.id, 200);
        } catch (error) {
          if (disposed) return;
          if (error instanceof ApiError && error.status === 404) {
            markGone();
            return;
          }
          // The server is unreachable; one stream attempt still runs below.
        }
        if (disposed || goneRef.current) return;
        retries += 1;
        if (retries > 1) {
          notify('Terminal disconnected. Reconnect when the server is back.', true);
          return;
        }
        notify('Terminal stream reconnecting…');
        reconnectTimer = window.setTimeout(() => {
          reconnectTimer = null;
          void (async () => {
            if (disposed || goneRef.current || !activeRef.current) return;
            // Re-read just before reconnecting so the backoff window is not lost.
            try {
              const output = await fetchTerminalOutput(session.id, 200);
              if (disposed || goneRef.current || !activeRef.current) return;
              writeOutputTail(output);
            } catch (error) {
              if (disposed) return;
              if (error instanceof ApiError && error.status === 404) {
                markGone();
                return;
              }
              // A failed refresh keeps the notice; still try the stream once.
            }
            if (disposed || goneRef.current || !activeRef.current) return;
            openStream();
          })();
        }, 1000);
      } finally {
        recovering = false;
      }
    };

    /** Manual retry from the disconnected banner; resets the one-retry budget. */
    const retry = () => {
      if (disposed || goneRef.current) return;
      clearReconnect();
      retries = 0;
      notify('Terminal reconnecting…');
      void recover();
    };
    retryRef.current = retry;

    let seeded = false;
    const seed = async () => {
      try {
        const output = await fetchTerminalOutput(session.id, 200);
        if (disposed || goneRef.current) return;
        // Hidden tabs close their SSE stream so many open sessions cannot exhaust
        // the browser's per-origin connection pool; reseed only when output moved.
        if (!seeded || output.text !== lastTail) writeOutputTail(output);
        seeded = true;
      } catch (error) {
        if (disposed) return;
        if (error instanceof ApiError && error.status === 404) markGone();
      }
    };
    const activate = () => {
      if (disposed || goneRef.current) return;
      notify(null);
      retries = 0;
      void seed().then(() => {
        if (!disposed && !goneRef.current && activeRef.current) openStream();
      });
    };
    const deactivate = () => {
      if (disposed) return;
      clearReconnect();
      closeStream();
    };
    streamControlRef.current = { activate, deactivate };

    const claimTakeover = () => {
      if (disposed) return;
      if (takeover.claim()) reportTakeover(session.id);
    };

    // Every byte goes to the server, including xterm's protocol replies, but
    // only real key presses count as the user taking over the prompt.
    const inputSubscription = term.onData((data) => {
      if (disposed) return;
      void writeTerminalInput(session.id, data).catch((error: unknown) => {
        if (error instanceof ApiError && error.status === 404) markGone();
      });
    });

    const keySubscription = term.onKey(() => claimTakeover());

    const pasteListener = () => claimTakeover();
    host.addEventListener('paste', pasteListener, true);

    const resizeSubscription = term.onResize(({ rows, cols }) => {
      if (disposed || !activeRef.current || rows < 2 || cols < 10) return;
      const last = lastSizeRef.current;
      if (last && last.rows === rows && last.cols === cols) return;
      lastSizeRef.current = { rows, cols };
      void resizeTerminalSession(session.id, rows, cols).catch((error: unknown) => {
        if (error instanceof ApiError && error.status === 404) markGone();
      });
    });

    const observer =
      typeof ResizeObserver === 'undefined'
        ? null
        : new ResizeObserver(() => fitVisible());
    observer?.observe(host);

    const frame = window.requestAnimationFrame(() => fitVisible());

    return () => {
      disposed = true;
      window.cancelAnimationFrame(frame);
      clearReconnect();
      observer?.disconnect();
      closeStream();
      retryRef.current = null;
      streamControlRef.current = null;
      host.removeEventListener('paste', pasteListener, true);
      inputSubscription.dispose();
      keySubscription.dispose();
      resizeSubscription.dispose();
      termRef.current = null;
      fitRef.current = null;
      lastSizeRef.current = null;
      term.dispose();
    };
    // The session id defines the instance; callbacks and theme are read live.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [session.id, fitVisible]);

  // Only the visible tab holds an SSE stream; hidden tabs close it and reseed
  // when activated, keeping the browser's per-origin connection pool available.
  useEffect(() => {
    if (active) streamControlRef.current?.activate();
    else streamControlRef.current?.deactivate();
  }, [active]);

  useLayoutEffect(() => {
    if (!active) return;
    const frame = window.requestAnimationFrame(() => {
      fitVisible();
      // Only a direct tab selection carries a request; Show Terminal does not.
      if (shouldFocusActivation(activeRef.current, focusRequest, consumedFocusRef.current)) {
        consumedFocusRef.current = focusRequest ?? null;
        termRef.current?.focus();
      }
    });
    return () => window.cancelAnimationFrame(frame);
  }, [active, focusRequest, fitVisible]);

  useEffect(() => {
    if (!active || !focusOnActivate) return undefined;
    const onFocus = () => termRef.current?.focus();
    window.addEventListener('focus', onFocus);
    return () => window.removeEventListener('focus', onFocus);
  }, [active, focusOnActivate]);

  useEffect(() => {
    if (termRef.current) termRef.current.options.theme = XTERM_THEMES[theme];
  }, [theme]);

  return (
    <div className="relative h-full w-full">
      <div ref={hostRef} className="ws-pty" data-active={active ? 'true' : 'false'} />
      {connectionLost ? (
        <div
          role="status"
          className="pointer-events-none absolute inset-x-0 top-0 flex items-center justify-between gap-2 border-b border-warn/40 bg-panel/95 px-2 py-1 font-mono text-[10.5px] text-warn"
        >
          <span className="min-w-0 truncate">{connectionLost}</span>
          {retryable ? (
            <button
              type="button"
              onClick={() => {
                setRetryable(false);
                retryRef.current?.();
              }}
              className="pointer-events-auto shrink-0 border border-warn/50 px-1.5 py-0.5 text-[10px] text-warn transition-colors hover:bg-raised focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
            >
              Reconnect
            </button>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
