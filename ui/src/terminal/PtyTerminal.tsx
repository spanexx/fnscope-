import { useCallback, useEffect, useLayoutEffect, useRef } from 'react';
import { FitAddon } from '@xterm/addon-fit';
import { Terminal as Xterm, type ITheme } from '@xterm/xterm';
import {
  ApiError,
  fetchTerminalOutput,
  resizeTerminalSession,
  subscribeTerminalSession,
  writeTerminalInput,
} from '../api';
import type { TerminalSessionView, TerminalStatus, ThemeName } from '../lib/types';
import { reportTakeover } from './takeover';

export interface PtyTerminalProps {
  session: TerminalSessionView;
  /** True only when this tab is visible; hidden tabs are never measured. */
  active: boolean;
  theme: ThemeName;
  onStatus?: (sessionId: string, status: TerminalStatus, exitCode: number | null) => void;
  /** Removes the tab when the server no longer knows the session. */
  onGone?: (sessionId: string) => void;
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
  theme,
  onStatus,
  onGone,
}: PtyTerminalProps) {
  const hostRef = useRef<HTMLDivElement>(null);
  const termRef = useRef<Xterm | null>(null);
  const fitRef = useRef<FitAddon | null>(null);
  const activeRef = useRef(active);
  const callbacksRef = useRef({ onStatus, onGone });
  const lastSizeRef = useRef<{ rows: number; cols: number } | null>(null);
  const takeoverSentRef = useRef(false);
  const goneRef = useRef(false);

  activeRef.current = active;
  callbacksRef.current = { onStatus, onGone };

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
    takeoverSentRef.current = false;
    goneRef.current = false;

    let disposed = false;
    let source: EventSource | null = null;

    const markGone = () => {
      if (goneRef.current) return;
      goneRef.current = true;
      callbacksRef.current.onGone?.(session.id);
    };

    const inputSubscription = term.onData((data) => {
      if (disposed) return;
      if (session.owner === 'agent' && !takeoverSentRef.current) {
        takeoverSentRef.current = true;
        reportTakeover(session.id);
      }
      void writeTerminalInput(session.id, data).catch((error: unknown) => {
        if (error instanceof ApiError && error.status === 404) markGone();
      });
    });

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

    // Seed from the stripped tail before attaching the live-only SSE stream.
    void fetchTerminalOutput(session.id, 100)
      .then((output) => {
        if (disposed) return;
        if (output.text) term.write(seedTerminalText(output.text));
        callbacksRef.current.onStatus?.(session.id, output.status, output.exitCode);
      })
      .catch((error: unknown) => {
        if (disposed) return;
        if (error instanceof ApiError && error.status === 404) markGone();
      })
      .finally(() => {
        if (disposed || goneRef.current) return;
        source = subscribeTerminalSession(session.id, {
          onOutput: (bytes) => {
            if (!disposed) term.write(bytes);
          },
          onStatus: (status, exitCode) => {
            if (!disposed) callbacksRef.current.onStatus?.(session.id, status, exitCode);
          },
        });
      });

    return () => {
      disposed = true;
      window.cancelAnimationFrame(frame);
      observer?.disconnect();
      source?.close();
      inputSubscription.dispose();
      resizeSubscription.dispose();
      termRef.current = null;
      fitRef.current = null;
      lastSizeRef.current = null;
      term.dispose();
    };
    // The session id defines the instance; callbacks and theme are read live.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [session.id, fitVisible]);

  useLayoutEffect(() => {
    if (!active) return;
    const frame = window.requestAnimationFrame(() => {
      fitVisible();
      termRef.current?.focus();
    });
    return () => window.cancelAnimationFrame(frame);
  }, [active, fitVisible]);

  useEffect(() => {
    if (termRef.current) termRef.current.options.theme = XTERM_THEMES[theme];
  }, [theme]);

  return <div ref={hostRef} className="ws-pty" data-active={active ? 'true' : 'false'} />;
}
