import React, { useEffect, useState } from 'react';
import { useAssistant } from './AssistantProvider';
import { deriveLiveStatus, liveStatusVisible } from './liveStatus';
import { normalizeToolVerb } from './streamFormat';

export interface LiveStatusStripProps {
  /** Effective invoke mode label (`simulate`, `live`, ...). */
  invokeMode: string;
  liveOperatorEnabled: boolean;
  onToggleLiveOperator?: () => void;
  /** Moves an in-flight turn to the background without stopping it. */
  onMoveToBackground?: () => void;
}

/**
 * Full-width bottom live strip inside the assistant panel: what the turn is
 * waiting on, the background shortcut and the invoke/Live Operator readouts.
 */
export default function LiveStatusStrip({
  invokeMode,
  liveOperatorEnabled,
  onToggleLiveOperator,
  onMoveToBackground,
}: LiveStatusStripProps) {
  const assistant = useAssistant();
  const [nowMs, setNowMs] = useState(() => Date.now());
  const live = deriveLiveStatus(assistant.turns, nowMs);
  const visible = liveStatusVisible(live, nowMs);
  const active = Boolean(live && !live.sealed);
  const ticking = Boolean(visible && live && !live.sealed);

  useEffect(() => {
    setNowMs(Date.now());
  }, [assistant.turns]);

  useEffect(() => {
    if (!ticking) return undefined;
    const timer = window.setInterval(() => setNowMs(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [ticking]);

  let label = 'Ready';
  if (visible && live) {
    const waitingShell = live.recent.some(
      (step) =>
        step.state === 'working' && normalizeToolVerb(step.label).verb === 'Shell'
    );
    if (live.phase === 'approval') label = 'Waiting for approval';
    else if (live.sealed) label = live.badge;
    else if (waitingShell) label = 'Waiting for shell';
    else label = live.label;
  }
  const showBackground = active && Boolean(onMoveToBackground);

  return (
    <footer
      data-live-status-strip
      aria-label="Assistant live status"
      className="flex shrink-0 items-center gap-2 border-t border-line bg-surface px-3 py-1.5 text-[11px] text-muted"
    >
      <span className="flex min-w-0 flex-1 items-center gap-2">
        <span
          aria-hidden="true"
          className={`h-1.5 w-1.5 shrink-0 rounded-full ${
            active
              ? 'animate-pulse bg-accent motion-reduce:animate-none'
              : live?.sealed
                ? 'bg-ok'
                : 'bg-accent/70'
          }`}
        />
        <span data-live-status-label className="min-w-0 truncate font-medium text-ink">
          {label}
        </span>
        {showBackground ? (
          <button
            type="button"
            data-live-background
            onClick={onMoveToBackground}
            title="Close the dock while the turn keeps running in the background (Ctrl+B)"
            className="shrink-0 rounded px-1 py-0.5 text-[11px] text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            Move to background
          </button>
        ) : null}
        <span className="hidden shrink-0 items-center gap-1 font-mono text-[9.5px] uppercase tracking-[0.08em] text-faint sm:inline-flex">
          <kbd className="rounded border border-line bg-raised px-1 py-px font-mono text-[9px] text-muted">
            CTRL
          </kbd>
          <kbd className="rounded border border-line bg-raised px-1 py-px font-mono text-[9px] text-muted">
            B
          </kbd>
        </span>
      </span>
      <span className="flex shrink-0 items-center gap-2 font-mono text-[10.5px] text-faint">
        <span data-live-invoke-mode className="hidden sm:inline">
          invoke: {invokeMode}
        </span>
        <span className="hidden h-3 w-px bg-line sm:inline-block" aria-hidden="true" />
        <button
          type="button"
          data-live-operator-toggle
          aria-pressed={liveOperatorEnabled}
          disabled={!onToggleLiveOperator}
          onClick={onToggleLiveOperator}
          title={
            liveOperatorEnabled
              ? 'Hide the floating Live Operator'
              : 'Show the floating Live Operator'
          }
          className="inline-flex items-center gap-1.5 rounded px-1 py-0.5 text-[11px] font-sans font-medium text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-default"
        >
          <span
            aria-hidden="true"
            className={`h-1.5 w-1.5 rounded-full ${
              liveOperatorEnabled ? 'bg-accent' : 'bg-faint'
            }`}
          />
          Live Operator
        </button>
      </span>
    </footer>
  );
}
