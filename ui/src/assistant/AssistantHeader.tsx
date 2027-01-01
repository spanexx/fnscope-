import React, { useEffect, useRef, useState } from 'react';
import {
  Activity,
  ArrowRight,
  ArrowUpRight,
  Check,
  ChevronDown,
  ChevronRight,
  Copy,
  Download,
  Eraser,
  FileText,
  Loader2,
  PanelBottom,
  Settings2,
  ShieldAlert,
  X,
} from 'lucide-react';
import IconButton from '../components/IconButton';
import OperatorMark from '../components/OperatorMark';
import { TOOL_MODE_LABEL, toolModeEnvOverrideNote } from './toolMode';
import type { AgentSessionView, ToolMode } from '../types/index';
import {
  ASSISTANT_TOOL_MODES,
  blueprintStripSummary,
  engineVersionLabel,
  orderSessionRows,
  relativeSessionTime,
  sessionPillSummary,
  sessionRowTitle,
} from './header';
import { sessionKindLabel, sessionStatusLabel } from './sessionViewer';
export interface AssistantHeaderProps {
  /** `target · project` parts; the target is never shortened by a pill. */
  headerLabel: { target: string; project: string; full: string };
  engineName: string;
  engineVersion: string;
  engineAvailable: boolean;
  toolMode: ToolMode;
  toolModeEnvOverride: boolean;
  savingToolMode: boolean;
  onToolModeChange(mode: ToolMode): void;
  /** Every loaded fnscope session for this project (main + subagents + watchers). */
  sessions: AgentSessionView[];
  viewingSessionId: string | null;
  /** Selecting the main row returns to the orchestrator thread (null). */
  onViewSession(id: string | null): void;
  onShowAllSessions(): void;
  externalSessionId: string | null;
  copiedSession: boolean;
  onCopySession(): void;
  onOpenLog(): void;
  nowMs: number;
  busy: boolean;
  canClear: boolean;
  onClear(): void;
  onExport(format: 'md' | 'json'): void;
  exporting?: boolean;
  panelMode: 'docked' | 'floating' | 'window';
  onDock?: () => void;
  onFloat?: () => void;
  canPopOut: boolean;
  onPopOut?: () => void;
  onOpenSettings?: () => void;
  onClose(): void;
  strip: ReturnType<typeof blueprintStripSummary>;
  inspecting: boolean;
  onInspect(): void;
}
const STRIP_TONE: Record<ReturnType<typeof blueprintStripSummary>['tone'], string> = {
  muted: 'text-muted',
  accent: 'text-accent',
  warn: 'text-warn',
  err: 'text-err',
  ok: 'text-ok',
};

/**
 * Single-line assistant header, consolidated session pill popover and the
 * flattened Blueprint strip. The popover keeps ENGINE, MODE, SESSION, SESSIONS
 * and the Clear/Export/Dock/Settings footer in one anchored surface.
 */
export default function AssistantHeader({
  headerLabel,
  engineName,
  engineVersion,
  engineAvailable,
  toolMode,
  toolModeEnvOverride,
  savingToolMode,
  onToolModeChange,
  sessions,
  viewingSessionId,
  onViewSession,
  onShowAllSessions,
  externalSessionId,
  copiedSession,
  onCopySession,
  onOpenLog,
  nowMs,
  busy,
  canClear,
  onClear,
  onExport,
  exporting = false,
  panelMode,
  onDock,
  onFloat,
  canPopOut,
  onPopOut,
  onOpenSettings,
  onClose,
  strip,
  inspecting,
  onInspect,
}: AssistantHeaderProps) {
  const [open, setOpen] = useState(false);
  const [exportMenu, setExportMenu] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const orderedSessions = orderSessionRows(sessions);

  useEffect(() => {
    if (!open) return undefined;
    const onPointerDown = (event: PointerEvent) => {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) {
        setOpen(false);
        setExportMenu(false);
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        setOpen(false);
        setExportMenu(false);
      }
    };
    document.addEventListener('pointerdown', onPointerDown);
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('pointerdown', onPointerDown);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, [open]);
  const togglePopover = () => {
    setExportMenu(false);
    setOpen((current) => !current);
  };
  const detachLabel = canPopOut && onPopOut ? 'Detach assistant' : 'Float assistant';
  const detachAction = canPopOut && onPopOut ? onPopOut : onFloat;
  const versionLabel = engineVersionLabel(engineVersion);
  const pillLabel = sessionPillSummary({
    engineName,
    modeLabel: TOOL_MODE_LABEL[toolMode],
    sessionCount: orderedSessions.length,
  });

  return (
    <div ref={rootRef} className="relative z-20 shrink-0">
      <header className="flex shrink-0 items-center gap-1.5 border-b border-line bg-surface px-3 py-2">
        <span
          className="grid h-7 w-7 shrink-0 place-items-center rounded-lg border border-accent/45 bg-accent/10 text-accent"
          title="fnscope assistant"
        >
          <OperatorMark size={15} />
        </span>
        {/* Static target label: the session pill is the single popover trigger. */}
        <div
          data-assistant-title
          title={headerLabel.full}
          className="flex min-w-0 flex-1 items-center gap-1.5 px-0.5 py-0.5"
        >
          <span className="max-w-full shrink-0 truncate text-[13.5px] font-semibold leading-5 text-ink">
            {headerLabel.target}
          </span>
          {headerLabel.project ? (
            <>
              <span className="shrink-0 text-[13px] leading-5 text-faint">{'\u00b7'}</span>
              <span className="min-w-0 truncate text-[13px] leading-5 text-muted">
                {headerLabel.project}
              </span>
            </>
          ) : null}
        </div>

        <button
          type="button"
          data-session-pill
          aria-haspopup="dialog"
          aria-expanded={open}
          aria-label={`${pillLabel} \u00b7 sessions and engine`}
          title={`${engineName} \u00b7 ${TOOL_MODE_LABEL[toolMode]} \u00b7 ${orderedSessions.length} session${orderedSessions.length === 1 ? '' : 's'}`}
          onClick={togglePopover}
          className={`inline-flex h-7 min-w-0 max-w-[46%] shrink-0 items-center gap-1.5 rounded-lg border px-2.5 text-[11.5px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
            open
              ? 'border-accent/45 bg-accent/10 text-ink'
              : 'border-line bg-panel text-ink hover:border-line-strong hover:bg-raised'
          }`}
        >
          <span
            aria-hidden="true"
            className={`h-1.5 w-1.5 shrink-0 rounded-full bg-accent ${
              busy ? 'animate-pulse motion-reduce:animate-none' : ''
            }`}
          />
          <span className="truncate" data-session-pill-label>
            {pillLabel}
          </span>
          <ChevronDown
            className={`h-3 w-3 shrink-0 text-faint transition-transform ${open ? 'rotate-180' : ''}`}
            aria-hidden="true"
          />
        </button>

        <div className="flex shrink-0 items-center gap-0.5">
          {panelMode === 'docked' ? (
            <>
              <IconButton
                label={detachLabel}
                size="sm"
                disabled={!detachAction}
                onClick={detachAction}
                title={
                  detachAction
                    ? canPopOut && onPopOut
                      ? 'Detach into a native window'
                      : 'Float the assistant over the canvas'
                    : 'Close the separate window to detach again'
                }
              >
                <ArrowUpRight className="h-3.5 w-3.5" aria-hidden="true" />
              </IconButton>
              <IconButton label="Close assistant" size="sm" onClick={onClose}>
                <X className="h-3.5 w-3.5" aria-hidden="true" />
              </IconButton>
            </>
          ) : null}
        </div>

        {open ? (
          <div
            role="dialog"
            aria-label="Assistant sessions and engine"
            data-session-popover
            className="absolute right-2 top-full z-40 mt-1 w-[336px] max-w-[calc(100%-1rem)] overflow-hidden rounded-lg border border-line-strong bg-panel shadow-2xl"
          >
            <div className="flex items-center justify-between gap-2 px-4 pt-3.5">
              <span className="font-mono text-[10px] font-semibold uppercase tracking-[0.14em] text-faint">
                Engine
              </span>
              <span className="flex min-w-0 items-center gap-2">
                <span className="truncate font-mono text-[12.5px] font-medium text-ink">
                  {engineName}
                </span>
                <span
                  className={`inline-flex shrink-0 items-center gap-1 rounded-full border px-1.5 py-0.5 text-[10px] font-medium ${
                    engineAvailable
                      ? 'border-ok/40 bg-ok/10 text-ok'
                      : 'border-line bg-raised text-faint'
                  }`}
                >
                  <span className="h-1 w-1 rounded-full bg-current" aria-hidden="true" />
                  {engineAvailable ? 'Live' : 'Offline'}
                </span>
                {versionLabel ? (
                  <span className="shrink-0 font-mono text-[11px] text-faint">{versionLabel}</span>
                ) : null}
              </span>
            </div>

            <div className="mt-2.5 flex items-center justify-between gap-3 px-4">
              <span className="font-mono text-[10px] font-semibold uppercase tracking-[0.14em] text-faint">
                Mode
              </span>
              <div
                role="group"
                aria-label="Tool mode"
                data-tool-mode-switch
                className="inline-flex items-center gap-0.5 rounded-lg border border-line bg-bg p-0.5"
              >
                {ASSISTANT_TOOL_MODES.map((mode) => {
                  const active = toolMode === mode;
                  return (
                    <button
                      key={mode}
                      type="button"
                      data-tool-mode={mode}
                      aria-pressed={active}
                      disabled={toolModeEnvOverride || savingToolMode}
                      title={
                        toolModeEnvOverride
                          ? 'FNSCOPE_OPENCODE_TOOL_MODE overrides this until the server restarts'
                          : `Use ${TOOL_MODE_LABEL[mode]} tools (respawns the engine on mismatch)`
                      }
                      onClick={() => {
                        if (!active) onToolModeChange(mode);
                      }}
                      className={`rounded-md px-2 py-0.5 text-[11px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-55 ${
                        active
                          ? 'bg-accent text-accent-ink shadow-sm'
                          : 'text-muted hover:bg-raised hover:text-ink'
                      }`}
                    >
                      {TOOL_MODE_LABEL[mode]}
                    </button>
                  );
                })}
              </div>
            </div>
            {toolModeEnvOverride ? (
              <p className="mt-1.5 px-4 text-[10.5px] leading-4 text-warn">
                {toolModeEnvOverrideNote(true)}
              </p>
            ) : null}
            {savingToolMode ? (
              <p className="mt-1 flex items-center gap-1.5 px-4 text-[10.5px] text-accent">
                <Loader2 className="h-2.5 w-2.5 animate-spin" aria-hidden="true" />
                Saving tool mode…
              </p>
            ) : null}

            <div className="my-3 border-t border-line" />

            <div className="px-4">
              <div className="flex items-center justify-between gap-2">
                <span className="font-mono text-[10px] font-semibold uppercase tracking-[0.14em] text-faint">
                  Session
                </span>
                {externalSessionId ? (
                  <span className="flex min-w-0 items-center gap-1">
                    <code
                      title={externalSessionId}
                      className="truncate rounded bg-bg px-1.5 py-0.5 font-mono text-[11px] text-ink"
                    >
                      {externalSessionId}
                    </code>
                    <button
                      type="button"
                      onClick={onCopySession}
                      aria-label="Copy engine session id"
                      title="Copy the full engine session id"
                      className="grid h-5 w-5 shrink-0 place-items-center rounded text-faint transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                    >
                      {copiedSession ? (
                        <Check className="h-3 w-3 text-ok" aria-hidden="true" />
                      ) : (
                        <Copy className="h-3 w-3" aria-hidden="true" />
                      )}
                    </button>
                  </span>
                ) : (
                  <span className="text-[11px] text-faint">No engine session yet</span>
                )}
              </div>
              <button
                type="button"
                data-session-log-button
                onClick={() => {
                  setOpen(false);
                  onOpenLog();
                }}
                className="mt-1 flex w-full items-center gap-2 rounded-md px-1 py-1.5 text-left text-[12.5px] text-ink transition-colors hover:bg-raised focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
              >
                <Activity className="h-3.5 w-3.5 shrink-0 text-muted" aria-hidden="true" />
                <span className="min-w-0 flex-1 truncate">Open trace &amp; logs</span>
                <ChevronRight className="h-3 w-3 shrink-0 text-faint" aria-hidden="true" />
              </button>
            </div>

            <div className="my-2 border-t border-line" />

            <div className="px-4 pb-1">
              <div className="font-mono text-[10px] font-semibold uppercase tracking-[0.14em] text-faint">
                Sessions ({orderedSessions.length})
              </div>
              {orderedSessions.length ? (
                <ul className="mt-1 max-h-[196px] overflow-y-auto overscroll-contain" aria-label="Sessions">
                  {orderedSessions.map((row) => {
                    const active = viewingSessionId
                      ? row.id === viewingSessionId
                      : row.sessionKind === 'main';
                    return (
                      <li key={row.id}>
                        <button
                          type="button"
                          data-session-pill-row={row.id}
                          data-session-active={active ? 'true' : undefined}
                          title={`${sessionKindLabel(row.sessionKind)} \u00b7 ${sessionStatusLabel(row.status)}`}
                          onClick={() => {
                            setOpen(false);
                            onViewSession(row.sessionKind === 'main' ? null : row.id);
                          }}
                          className={`flex w-full min-w-0 items-center gap-2 border-l-2 px-1.5 py-1.5 text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                            active
                              ? 'border-accent bg-accent/[0.06]'
                              : 'border-transparent hover:bg-raised/60'
                          }`}
                        >
                          <span
                            className={`min-w-0 flex-1 truncate text-[12.5px] ${
                              active ? 'font-semibold text-ink' : 'text-muted'
                            }`}
                          >
                            {sessionRowTitle(row, headerLabel.full)}
                          </span>
                          {active ? (
                            <span className="shrink-0 rounded border border-accent/40 bg-accent/10 px-1.5 py-0.5 text-[9.5px] font-medium text-accent">
                              Viewing
                            </span>
                          ) : (
                            <span className="shrink-0 font-mono text-[10.5px] tabular-nums text-faint">
                              {relativeSessionTime(row.updatedAt, nowMs)}
                            </span>
                          )}
                        </button>
                      </li>
                    );
                  })}
                </ul>
              ) : (
                <p className="mt-1 text-[11.5px] text-faint">
                  Sessions appear after the first turn.
                </p>
              )}
              <button
                type="button"
                data-session-view-all
                onClick={() => {
                  setOpen(false);
                  onShowAllSessions();
                }}
                className="mb-1 mt-1 inline-flex items-center gap-1 text-[11.5px] text-muted transition-colors hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
              >
                View all {orderedSessions.length} session{orderedSessions.length === 1 ? '' : 's'}
                <ChevronRight className="h-3 w-3" aria-hidden="true" />
              </button>
            </div>

            <div className="border-t border-line">
              {exportMenu ? (
                <div
                  role="menu"
                  aria-label="Export session format"
                  data-session-export-menu
                  className="flex items-center gap-1 border-b border-line/70 px-3 py-1.5"
                >
                  <span className="mr-1 font-mono text-[10px] uppercase tracking-[0.08em] text-faint">
                    Export
                  </span>
                  <button
                    type="button"
                    role="menuitem"
                    disabled={exporting}
                    onClick={() => {
                      setExportMenu(false);
                      setOpen(false);
                      onExport('md');
                    }}
                    className="inline-flex items-center gap-1 rounded border border-line bg-bg px-1.5 py-0.5 text-[11px] text-ink transition-colors hover:border-accent/40 hover:text-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:opacity-50"
                  >
                    <FileText className="h-3 w-3 text-muted" aria-hidden="true" />
                    Markdown
                  </button>
                  <button
                    type="button"
                    role="menuitem"
                    disabled={exporting}
                    onClick={() => {
                      setExportMenu(false);
                      setOpen(false);
                      onExport('json');
                    }}
                    className="inline-flex items-center gap-1 rounded border border-line bg-bg px-1.5 py-0.5 text-[11px] text-ink transition-colors hover:border-accent/40 hover:text-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:opacity-50"
                  >
                    <Download className="h-3 w-3 text-muted" aria-hidden="true" />
                    JSON
                  </button>
                </div>
              ) : null}
              <div className="flex items-center justify-between px-2 py-1.5" data-session-popover-footer>
                <button
                  type="button"
                  disabled={busy || !canClear}
                  onClick={() => {
                    setOpen(false);
                    onClear();
                  }}
                  title="Start a new working focus; every message stays archived in SQLite"
                  className="inline-flex items-center gap-1.5 rounded-md px-2 py-1 text-[11.5px] text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-45"
                >
                  <Eraser className="h-3.5 w-3.5" aria-hidden="true" />
                  Clear
                </button>
                <button
                  type="button"
                  aria-expanded={exportMenu}
                  onClick={() => setExportMenu((current) => !current)}
                  title="Export this session as Markdown or JSON"
                  className={`inline-flex items-center gap-1.5 rounded-md px-2 py-1 text-[11.5px] transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-45 ${
                    exportMenu ? 'text-accent' : 'text-muted'
                  }`}
                >
                  <Download className="h-3.5 w-3.5" aria-hidden="true" />
                  Export
                </button>
                <button
                  type="button"
                  disabled={panelMode === 'docked' || !onDock}
                  onClick={() => {
                    if (!onDock) return;
                    setOpen(false);
                    onDock();
                  }}
                  title={
                    panelMode === 'docked'
                      ? 'Already docked'
                      : onDock
                        ? 'Dock the assistant back into the workspace'
                        : 'Close the separate window to dock'
                  }
                  className="inline-flex items-center gap-1.5 rounded-md px-2 py-1 text-[11.5px] text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-45"
                >
                  <PanelBottom className="h-3.5 w-3.5" aria-hidden="true" />
                  Dock
                </button>
                <button
                  type="button"
                  disabled={!onOpenSettings}
                  onClick={() => {
                    setOpen(false);
                    onOpenSettings?.();
                  }}
                  title="Set up the AI provider"
                  className="inline-flex items-center gap-1.5 rounded-md px-2 py-1 text-[11.5px] text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-45"
                >
                  <Settings2 className="h-3.5 w-3.5" aria-hidden="true" />
                  Settings
                </button>
              </div>
            </div>
          </div>
        ) : null}
      </header>

      <section
        data-blueprint-panel
        aria-label="Blueprint check"
        className="flex shrink-0 items-center gap-2 border-b border-line bg-surface px-3 py-1.5"
      >
        <ShieldAlert className="h-3.5 w-3.5 shrink-0 text-accent" aria-hidden="true" />
        <span
          className="min-w-0 flex-1 truncate text-[12px] leading-5 text-muted"
          title={strip.label}
          data-blueprint-strip
        >
          <span className="font-semibold text-ink">Blueprint</span>
          <span className="text-faint"> {'\u00b7'} </span>
          <span data-blueprint-status={strip.tone} className={STRIP_TONE[strip.tone]}>
            {strip.status}
          </span>
          <span className="text-faint"> {'\u00b7'} </span>
          <span className="font-mono text-[11.5px] tabular-nums text-faint">{strip.metric}</span>
        </span>
        <button
          type="button"
          data-blueprint-inspect
          onClick={onInspect}
          disabled={inspecting}
          aria-label="Inspect Blueprint"
          title="Open the Blueprint Issues modal"
          className="inline-flex shrink-0 items-center gap-1 rounded-md px-1.5 py-0.5 text-[12px] font-medium text-accent transition-colors hover:bg-accent/10 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-60"
        >
          {inspecting ? (
            <Loader2 className="h-3 w-3 animate-spin motion-reduce:animate-none" aria-hidden="true" />
          ) : null}
          Inspect
          <ArrowRight className="h-3 w-3" aria-hidden="true" />
        </button>
      </section>
    </div>
  );
}
