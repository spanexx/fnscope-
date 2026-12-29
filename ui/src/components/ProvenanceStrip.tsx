import React from 'react';
import { Loader2, Shield } from 'lucide-react';
import Badge from './Badge';
import { formatCount } from '../lib/format';
import { formatGeneratedAt, graphSummary } from '../graph/graph';
import { isLiveMode, liveRunnerLabel } from '../invoke/invokeMode';
import type { FnGraph, ScopeDescriptor, ShellStatus } from '../types/index';
import { SourceControlTrigger } from '../source-control';

/** One live operation shown in the status bar. */
export interface ActivityState {
  label: string;
  detail?: string;
  startedAt: number;
}

interface ProvenanceStripProps {
  status: ShellStatus;
  scope: ScopeDescriptor | null;
  graph: FnGraph | null;
  compatibility: boolean;
  activity?: ActivityState | null;
  /** Whether the floating Live Operator surface is on. */
  liveOperatorEnabled: boolean;
  onToggleLiveOperator: () => void;
  /** Pending Source Control change count shown in the status-bar badge. */
  sourceControlCount?: number;
  /** Whether the Source Control overlay drawer is open. */
  sourceControlOpen?: boolean;
  onOpenSourceControl?: () => void;
}

/** Footer proving where the data came from and what is currently active. */
export default function ProvenanceStrip({
  status,
  scope,
  graph,
  compatibility,
  activity = null,
  liveOperatorEnabled,
  onToggleLiveOperator,
  sourceControlCount = 0,
  sourceControlOpen = false,
  onOpenSourceControl,
}: ProvenanceStripProps) {
  const summary = graph ? graphSummary(graph) : null;
  const [now, setNow] = React.useState(() => Date.now());
  React.useEffect(() => {
    if (!activity) return;
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [activity]);
  const elapsed = activity ? Math.max(0, Math.floor((now - activity.startedAt) / 1000)) : 0;
  const invokeLabel = scope
    ? scope.invokeMode === 'simulate'
      ? 'invoke: simulate'
      : isLiveMode(scope.invokeMode)
        ? `invoke: ${liveRunnerLabel(scope.invokeMode).toLowerCase()}`
        : 'invoke: unknown'
    : 'invoke: \u2014';

  return (
    <footer className="ws-provenance" aria-label="Data provenance">
      {activity ? (
        <span
          role="status"
          aria-live="polite"
          className="inline-flex min-w-0 shrink-0 items-center gap-1.5 text-accent"
        >
          <Loader2 className="h-3 w-3 animate-spin motion-reduce:animate-none" aria-hidden="true" />
          <span className="shrink-0 font-medium">{activity.label}</span>
          {activity.detail ? (
            <span
              className="hidden min-w-0 max-w-[260px] truncate text-muted sm:inline"
              title={activity.detail}
            >
              {activity.detail}
            </span>
          ) : null}
          <span className="shrink-0 tabular-nums text-faint">{elapsed}s</span>
        </span>
      ) : (
        <span className="inline-flex shrink-0 items-center gap-1 text-muted">
          <Shield className="h-3 w-3 text-ok" aria-hidden="true" />
          Local only
        </span>
      )}
      <span className="hidden h-3 w-px shrink-0 bg-line sm:block" />
      <span className="min-w-0 truncate" title={scope?.rootDir || undefined}>
        root: {scope?.rootDir || '\u2014'}
      </span>
      {summary ? (
        <>
          <span className="hidden h-3 w-px shrink-0 bg-line sm:block" />
          <span className="shrink-0">
            {formatCount(summary.functionCount)} fns {'\u00b7'} {formatCount(summary.fileCount)} files
          </span>
        </>
      ) : null}
      {graph ? (
        <>
          <span className="hidden h-3 w-px shrink-0 bg-line md:block" />
          <span className="hidden shrink-0 md:inline">
            generated {formatGeneratedAt(graph.generatedAt)}
          </span>
        </>
      ) : null}
      <span className="ml-auto hidden h-3 w-px shrink-0 bg-line sm:block" />
      <span className="shrink-0">{invokeLabel}</span>
      <button
        type="button"
        aria-label="Live Operator"
        aria-pressed={liveOperatorEnabled}
        disabled={!scope}
        onClick={onToggleLiveOperator}
        title={scope ? 'Toggle the floating Live Operator' : 'Open a project first'}
        className="inline-flex shrink-0 items-center gap-1.5 rounded border border-line bg-surface px-1.5 py-0.5 text-[10.5px] font-medium text-muted transition-colors hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40"
      >
        <span
          aria-hidden="true"
          className={`h-1.5 w-1.5 rounded-full ${
            liveOperatorEnabled ? 'bg-accent' : 'bg-faint'
          }`}
          style={
            liveOperatorEnabled
              ? { boxShadow: '0 0 6px rgb(var(--accent) / 0.8)' }
              : undefined
          }
        />
        Live Operator
      </button>
      <SourceControlTrigger
        count={sourceControlCount}
        active={sourceControlOpen}
        disabled={!scope || !onOpenSourceControl}
        onToggle={onOpenSourceControl ?? (() => undefined)}
      />
      {status === 'loading' ? <Badge tone="neutral">loading</Badge> : null}
      {status === 'error' ? <Badge tone="err">load error</Badge> : null}
      {status === 'empty' ? <Badge tone="warn">empty</Badge> : null}
      {compatibility ? <Badge tone="warn">legacy single-scope API</Badge> : null}
    </footer>
  );
}
