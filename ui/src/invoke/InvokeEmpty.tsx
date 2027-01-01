import React from 'react';
import { Inbox, Play, SquareTerminal, X } from 'lucide-react';
import Badge from '../components/Badge';
import Button from '../components/Button';
import EmptyState from '../components/EmptyState';
import IconButton from '../components/IconButton';
import { LoadingState } from '../components/StatusState';
import { isLiveMode, liveRunnerLabel } from './invokeMode';
import { PANEL_WINDOW } from '../state/panelRecovery';
import { useFloatingPanelFrame } from '../components/panelWindowChrome';
import { workspaceLabel } from '../scope/workspaceIdentity';
import { runShortcutHint } from '../state/shortcuts';
import type { ScopeDescriptor, ShellStatus } from '../types/index';

interface InvokeEmptyProps {
  scope: ScopeDescriptor | null;
  compatibility: boolean;
  status: ShellStatus;
  onClose: () => void;
}

/**
 * Screens the sandbox shows before it has a real function: same frame and mode
 * badge as a run, but no arguments, no trace and an explicit reason.
 */
export default function InvokeEmpty({
  scope,
  compatibility,
  status,
  onClose,
}: InvokeEmptyProps) {
  const floatingFrame = useFloatingPanelFrame();
  const hideWindowChrome = PANEL_WINDOW === 'inspector' || floatingFrame;
  const legacy = compatibility || Boolean(scope?.compatibility);
  const route = scope
    ? legacy
      ? 'POST /api/invoke'
      : `POST /api/scopes/${encodeURIComponent(scope.id)}/invoke`
    : 'POST /api/scopes/{id}/invoke';

  const modeLabel = scope
    ? scope.invokeMode === 'simulate'
      ? 'Simulate'
      : isLiveMode(scope.invokeMode)
        ? liveRunnerLabel(scope.invokeMode)
        : legacy
          ? 'Legacy API'
          : 'Mode unknown'
    : legacy
      ? 'Legacy API'
      : 'Mode unknown';
  const modeTone =
    isLiveMode(scope?.invokeMode) ? 'ok' : scope?.invokeMode === 'simulate' ? 'neutral' : 'warn';

  const empty = (() => {
    if (status === 'loading') {
      return (
        <LoadingState
          label={scope ? `Loading ${workspaceLabel(scope)}` : 'Waiting for the folder'}
          detail="The sandbox follows the selected folder and function."
        />
      );
    }
    if (status === 'error') {
      return (
        <EmptyState
          compact
          icon={<SquareTerminal className="h-4 w-4" aria-hidden="true" />}
          title="Folder unavailable"
          description="The sandbox unlocks when the selected folder loads."
        />
      );
    }
    if (!scope) {
      return (
        <EmptyState
          compact
          icon={<Inbox className="h-4 w-4" aria-hidden="true" />}
          title="No folder open"
          description="Create a project or open a folder to use the sandbox."
        />
      );
    }
    if (status === 'empty') {
      return (
        <EmptyState
          compact
          icon={<Inbox className="h-4 w-4" aria-hidden="true" />}
          title="No functions in this folder"
          description="Add code files and scan to attach functions that can run here."
        />
      );
    }
    return (
      <EmptyState
        compact
        icon={<SquareTerminal className="h-4 w-4" aria-hidden="true" />}
        title="No function selected"
        description="Choose a function in the explorer to build its real argument template."
      />
    );
  })();

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex h-11 shrink-0 items-center justify-between gap-2 border-b border-line px-3">
        <div className="flex min-w-0 items-center gap-2">
          <SquareTerminal className="h-4 w-4 shrink-0 text-accent" aria-hidden="true" />
          <span className="truncate text-[14px] font-medium text-ink">Invoke sandbox</span>
          <Badge tone={modeTone}>{modeLabel}</Badge>
        </div>
        {hideWindowChrome ? null : <IconButton label="Close invoke sandbox" size="sm" onClick={onClose}>
          <X className="h-3.5 w-3.5" aria-hidden="true" />
        </IconButton>}
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto p-3">
        {empty}

        <div className="mt-3 rounded-md border border-line bg-bg p-2.5">
          <div className="font-mono text-[11px] uppercase tracking-[0.12em] text-faint">Route</div>
          <div className="mt-1 break-all font-mono text-[12px] text-ink">{route}</div>
        </div>

        <p className="mt-2 text-[12px] leading-4 text-muted">
          {isLiveMode(scope?.invokeMode)
            ? `This scope is configured for ${liveRunnerLabel(scope?.invokeMode)} execution; a run posts the real request.`
            : scope?.invokeMode === 'simulate'
              ? 'This scope is simulate-only. A run returns the server’s simulated trace and says so.'
              : legacy
                ? 'The legacy single-scope API does not report an invoke mode; the response is shown as returned.'
                : 'Invoke mode arrives with the scope descriptor.'}
        </p>
      </div>

      <div className="shrink-0 border-t border-line p-2.5">
        <Button block disabled title="Select a function before running it">
          <Play className="h-3.5 w-3.5" aria-hidden="true" />
          Run function
        </Button>
        <p className="mt-1.5 text-center font-mono text-[11px] text-faint">
          {runShortcutHint()} / select a function first
        </p>
      </div>
    </div>
  );
}
