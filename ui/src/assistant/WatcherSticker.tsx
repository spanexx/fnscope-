import { useEffect, useRef, useState } from 'react';
import { Eye, Loader2, Pause, Play, X } from 'lucide-react';
import Badge from '../components/Badge';
import type {
  WatcherCountdownAction,
  WatcherFinding,
  WatcherRunResponse,
  WatcherScopeView,
} from '../lib/types';
import {
  canStageWatcherRun,
  countdownClock,
  watcherCountdownPercent,
  watcherDisplayFindings,
  watcherStickerSummary,
  watcherStopLabel,
  watcherStopTone,
  watcherVerdictLabel,
  watcherVerdictTone,
} from './watcher';

/**
 * Persistent watcher sticker: a compact tab beside the assistant panel (or on
 * the viewport's right edge while the panel is closed). Expanding it shows the
 * live supervisor rows with countdown, stop, verdict and manual actions.
 */
export default function WatcherSticker({
  rows,
  runs,
  findingsByWatcher,
  busy,
  control,
  error,
  panelOpen,
  panelWidth = 0,
  onRun,
  onControl,
  onStage,
}: {
  rows: readonly WatcherScopeView[];
  runs: Readonly<Record<string, WatcherRunResponse>>;
  findingsByWatcher: Readonly<Record<string, WatcherFinding[]>>;
  busy: string | null;
  control: string | null;
  error: string | null;
  panelOpen: boolean;
  panelWidth?: number;
  onRun: (row: WatcherScopeView) => void;
  onControl: (row: WatcherScopeView, action: WatcherCountdownAction) => void;
  onStage: (run: WatcherRunResponse) => void;
}) {
  const [expanded, setExpanded] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const summary = watcherStickerSummary(rows);

  // Dismiss the popover on an outside click or Escape so it never traps the canvas.
  useEffect(() => {
    if (!expanded) return undefined;
    const onPointer = (event: MouseEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) setExpanded(false);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') setExpanded(false);
    };
    window.addEventListener('mousedown', onPointer);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.removeEventListener('mousedown', onPointer);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [expanded]);

  if (!rows.length) return null;

  const dotTone =
    summary.tone === 'err'
      ? 'bg-err'
      : summary.tone === 'active'
        ? 'animate-pulse bg-accent motion-reduce:animate-none'
        : summary.tone === 'ok'
          ? 'bg-ok'
          : 'bg-faint';

  return (
    <div
      ref={rootRef}
      data-watcher-sticker={panelOpen ? 'docked' : 'floating'}
      data-watcher-sticker-tone={summary.tone}
      style={panelOpen ? { right: panelWidth } : undefined}
      className={`fixed top-[132px] z-30 flex items-start ${panelOpen ? '' : 'right-0'}`}
    >
      {expanded ? (
        <section
          id="watcher-sticker-list"
          aria-label="Watchers"
          className="mr-1 flex max-h-[min(72vh,36rem)] w-[23rem] flex-col rounded-lg border border-line bg-panel/95 shadow-lg backdrop-blur"
        >
          <div className="flex shrink-0 items-center gap-1.5 border-b border-line/70 px-2 py-1.5">
            <span className="text-[10px] font-semibold uppercase tracking-[0.08em] text-muted">
              Watchers
            </span>
            <span className="font-mono text-[9px] text-faint">
              {summary.enabled}/{summary.total} on
            </span>
            {summary.active ? (
              <span className="rounded-full border border-accent/40 bg-accent/10 px-1.5 py-px text-[9px] font-medium text-accent">
                Live
              </span>
            ) : null}
            <button
              type="button"
              onClick={() => setExpanded(false)}
              aria-label="Close watchers"
              title="Close watchers"
              className="ml-auto shrink-0 rounded p-0.5 text-faint hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50"
            >
              <X className="h-3 w-3" aria-hidden="true" />
            </button>
          </div>

          <ul className="min-h-0 flex-1 space-y-2 overflow-y-auto overscroll-contain p-2">
            {rows.map((row) => {
              const run = runs[row.profile.id];
              const findings = watcherDisplayFindings(run, findingsByWatcher[row.profile.id]);
              const stageable = canStageWatcherRun(run);
              return (
                <li key={row.profile.id} data-watcher-row={row.profile.id} className="min-w-0">
                  <div className="flex min-w-0 items-center gap-1.5">
                    <span
                      className={`h-1.5 w-1.5 shrink-0 rounded-full ${row.enabled ? 'bg-ok' : 'bg-faint'}`}
                      title={
                        row.enabled ? 'Enabled for this project' : 'Disabled for this project'
                      }
                      aria-hidden="true"
                    />
                    <span
                      className="min-w-0 shrink truncate text-[11px] font-medium text-ink"
                      title={`${row.profile.name} · ${row.profile.model ?? 'assistant model'}`}
                    >
                      {row.profile.name}
                    </span>
                    <span
                      className="min-w-0 flex-1 truncate font-mono text-[9.5px] text-faint"
                      title={row.lastFinding || row.profile.instructions}
                    >
                      {row.lastFinding || (row.enabled ? 'Idle' : 'Off')}
                    </span>
                    <button
                      type="button"
                      onClick={() => onRun(row)}
                      disabled={busy !== null}
                      title="Run the read-only check now; it never sends a turn"
                      className="inline-flex shrink-0 items-center gap-1 rounded border border-line bg-surface px-1.5 py-0.5 text-[10px] font-medium text-muted transition-colors hover:border-line-strong hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-50"
                    >
                      {busy === row.profile.id ? (
                        <Loader2 className="h-2.5 w-2.5 animate-spin" aria-hidden="true" />
                      ) : (
                        <Play className="h-2.5 w-2.5" aria-hidden="true" />
                      )}
                      Run check
                    </button>
                    <button
                      type="button"
                      onClick={() => {
                        if (run && stageable) onStage(run);
                      }}
                      disabled={!stageable}
                      title={
                        stageable
                          ? 'Fill the composer with the staged prompt; nothing is sent'
                          : 'No next prompt to stage'
                      }
                      className="inline-flex shrink-0 items-center gap-1 rounded border border-accent/40 bg-accent/10 px-1.5 py-0.5 text-[10px] font-medium text-accent transition-colors hover:bg-accent/20 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40"
                    >
                      Stage
                    </button>
                  </div>

                  {row.countdown ? (
                    <div
                      data-watcher-countdown={row.countdown.watcherId}
                      data-countdown-state={row.countdown.state}
                      className="mt-1 rounded border border-accent/30 bg-accent/[0.05] px-2 py-1.5"
                    >
                      <div className="flex min-w-0 flex-wrap items-center gap-1.5">
                        <span
                          className="shrink-0 font-mono text-[10px] font-medium text-accent"
                          title={`${row.countdown.remainingSeconds}s of ${row.countdown.totalSeconds}s left`}
                        >
                          {countdownClock(row.countdown.remainingSeconds)}
                        </span>
                        <span
                          className="min-w-0 flex-1 truncate text-[10.5px] text-muted"
                          title={row.countdown.prompt}
                        >
                          {row.countdown.state === 'paused' ? 'Paused' : 'Auto-continue'}
                          {row.countdown.state === 'paused' ? ' \u00b7 ' : ': '}
                          {row.countdown.prompt}
                        </span>
                        <button
                          type="button"
                          data-countdown-action={
                            row.countdown.state === 'paused' ? 'resume' : 'pause'
                          }
                          onClick={() =>
                            onControl(
                              row,
                              row.countdown?.state === 'paused' ? 'resume' : 'pause'
                            )
                          }
                          disabled={control !== null}
                          title={
                            row.countdown.state === 'paused'
                              ? 'Resume the countdown'
                              : 'Freeze the countdown until resumed'
                          }
                          className="inline-flex shrink-0 items-center gap-1 rounded border border-line bg-surface px-1.5 py-0.5 text-[10px] font-medium text-muted transition-colors hover:border-line-strong hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40"
                        >
                          {row.countdown.state === 'paused' ? (
                            <Play className="h-2.5 w-2.5" aria-hidden="true" />
                          ) : (
                            <Pause className="h-2.5 w-2.5" aria-hidden="true" />
                          )}
                          {row.countdown.state === 'paused' ? 'Resume' : 'Pause'}
                        </button>
                        <button
                          type="button"
                          data-countdown-action="cancel"
                          onClick={() => onControl(row, 'cancel')}
                          disabled={control !== null}
                          title="Cancel automatic continuation"
                          className="inline-flex shrink-0 items-center gap-1 rounded border border-line bg-surface px-1.5 py-0.5 text-[10px] font-medium text-muted transition-colors hover:border-err/40 hover:text-err focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40"
                        >
                          <X className="h-2.5 w-2.5" aria-hidden="true" />
                          Cancel
                        </button>
                        <button
                          type="button"
                          data-countdown-action="take_over"
                          onClick={() => onControl(row, 'take_over')}
                          disabled={control !== null}
                          title="Stop the countdown and put the prompt in the composer"
                          className="inline-flex shrink-0 items-center gap-1 rounded border border-accent/40 bg-accent/10 px-1.5 py-0.5 text-[10px] font-medium text-accent transition-colors hover:bg-accent/20 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40"
                        >
                          Take over
                        </button>
                      </div>
                      <div className="mt-1 h-1 overflow-hidden rounded-full bg-line/60">
                        <div
                          className="h-full rounded-full bg-accent transition-[width] duration-500"
                          style={{ width: `${watcherCountdownPercent(row.countdown)}%` }}
                        />
                      </div>
                    </div>
                  ) : null}

                  {row.stop ? (
                    <div
                      data-watcher-stop={row.stop.reason}
                      role="status"
                      className="mt-1 flex min-w-0 items-start gap-1.5 rounded border border-warn/35 bg-warn/10 px-2 py-1 text-[10.5px] leading-4"
                    >
                      <Badge tone={watcherStopTone(row.stop.reason)}>
                        {watcherStopLabel(row.stop.reason)}
                      </Badge>
                      <span className="min-w-0 break-words text-muted">{row.stop.message}</span>
                    </div>
                  ) : null}

                  {run || findings.length ? (
                    <div
                      data-watcher-verdict
                      className="mt-1 rounded border border-line bg-surface/70 px-2 py-1.5"
                    >
                      {run ? (
                        <div className="flex min-w-0 flex-wrap items-center gap-1">
                          <Badge tone={watcherVerdictTone(run.verdict)}>
                            {watcherVerdictLabel(run.verdict)}
                          </Badge>
                          <span className="min-w-0 text-[10.5px] leading-4 text-muted">
                            {run.rationale}
                          </span>
                        </div>
                      ) : null}
                      {findings.length ? (
                        <ul
                          data-watcher-findings
                          className={`${run ? 'mt-1 ' : ''}space-y-0.5`}
                        >
                          {findings.slice(0, 4).map((finding) => (
                            <li key={finding.key} className="flex min-w-0 items-start gap-1">
                              <Badge
                                tone={
                                  finding.severity === 'error'
                                    ? 'err'
                                    : finding.severity === 'warn'
                                      ? 'warn'
                                      : 'accent'
                                }
                              >
                                {finding.severity}
                              </Badge>
                              <span className="min-w-0 break-words text-[10.5px] leading-4 text-muted">
                                <span className="text-ink">{finding.title}</span>
                                {finding.detail ? ` \u00b7 ${finding.detail}` : ''}
                              </span>
                            </li>
                          ))}
                        </ul>
                      ) : null}
                      {findings.length > 4 ? (
                        <p className="mt-0.5 font-mono text-[9.5px] text-faint">
                          +{findings.length - 4} more findings
                        </p>
                      ) : null}
                    </div>
                  ) : null}
                </li>
              );
            })}
          </ul>

          {error ? (
            <p
              role="alert"
              className="shrink-0 border-t border-line/70 px-2 py-1.5 text-[10.5px] leading-4 text-err"
            >
              {error}
            </p>
          ) : null}
        </section>
      ) : null}

      <button
        type="button"
        onClick={() => setExpanded((current) => !current)}
        aria-expanded={expanded}
        aria-controls="watcher-sticker-list"
        aria-label={expanded ? 'Hide watchers' : 'Show watchers'}
        title={`${summary.enabled}/${summary.total} watchers on`}
        className="inline-flex shrink-0 items-center gap-1 rounded-l-md border border-r-0 border-line bg-panel/95 px-1.5 py-1 text-[10px] font-medium uppercase tracking-[0.06em] text-muted shadow-md backdrop-blur transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
      >
        <Eye className="h-3 w-3 shrink-0 text-accent" aria-hidden="true" />
        <span>Watchers</span>
        <span aria-hidden="true" className={`h-1.5 w-1.5 shrink-0 rounded-full ${dotTone}`} />
      </button>
    </div>
  );
}
