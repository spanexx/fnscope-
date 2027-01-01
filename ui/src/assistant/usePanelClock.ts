import { useEffect } from 'react';

/**
 * Keeps the assistant's relative timestamps warm without waking an idle panel
 * every second: fast while a turn is busy, slow while reading history.
 */
export function usePanelClock(
  open: boolean,
  busy: boolean,
  setNowMs: (now: number) => void
): void {
  useEffect(() => {
    if (!open) return undefined;
    setNowMs(Date.now());
    const timer = window.setInterval(() => setNowMs(Date.now()), busy ? 1000 : 30000);
    return () => window.clearInterval(timer);
  }, [open, busy, setNowMs]);
}
