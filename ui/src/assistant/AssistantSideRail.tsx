import React, { useEffect, useMemo, useState } from 'react';
import { Check, Circle, Eye, ListChecks, Loader2, ShieldAlert, Sparkles } from 'lucide-react';
import { fetchScopeWatchers } from '../api';
import type { DraftFnRecord, WatcherScopeView } from '../types/index';
import { useAssistant } from './AssistantProvider';
import { latestTasks } from './scopes';

export interface AssistantSideRailProps {
  steps: number;
  callers: number;
  drafts: DraftFnRecord[];
  inspecting: boolean;
  onInspect?: () => void;
  onOpenWatchers?: (watcherId?: string | null) => void;
}

/** Visual tone for one watcher row, matching the edge watcher sticker. */
function watcherTone(row: WatcherScopeView): 'err' | 'accent' | 'warn' | 'ok' | 'faint' {
  if (row.stop) return 'err';
  if (row.countdown && row.countdown.state !== 'paused') return 'accent';
  if (row.countdown) return 'warn';
  if (row.enabled) return 'ok';
  return 'faint';
}

function watcherDetail(row: WatcherScopeView): string {
  if (row.countdown) {
    const state = row.countdown.state === 'paused' ? 'paused' : 'live';
    return `${row.countdown.remainingSeconds}s ${state}`;
  }
  if (row.stop) return row.stop.reason || 'stopped';
  if (row.lastFinding) return row.lastFinding;
  if (row.enabled) return 'watching';
  return 'off';
}

/**
 * Dedicated left rail for detached/wide assistant panels. It carries live
 * Tasks, Watchers and Blueprint State so edge stickers never overlap the
 * transcript column on the left edge.
 */
export default function AssistantSideRail({
  steps,
  callers,
  drafts,
  inspecting,
  onInspect,
  onOpenWatchers,
}: AssistantSideRailProps) {
  const { scope, turns, inspection } = useAssistant();
  const tasks = useMemo(() => latestTasks(turns), [turns]);
  const [watchers, setWatchers] = useState<WatcherScopeView[]>([]);
  const scopeId = scope?.id ?? null;
  const compatibility = scope?.compatibility === true;

  useEffect(() => {
    setWatchers([]);
    if (!scope || compatibility) return undefined;
    const controller = new AbortController();
    const load = () => {
      fetchScopeWatchers(scope, controller.signal)
        .then((rows) => {
          if (!controller.signal.aborted) setWatchers(rows);
        })
        .catch(() => {
          if (!controller.signal.aborted) setWatchers([]);
        });
    };
    load();
    const timer = window.setInterval(load, 1500);
    window.addEventListener('fnscope:watcher-run', load);
    return () => {
      controller.abort();
      window.clearInterval(timer);
      window.removeEventListener('fnscope:watcher-run', load);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scopeId, compatibility]);

  const issueCount = inspection?.issues.length ?? null;

  return (
    <aside
      data-assistant-rail
      aria-label="Assistant side rail"
      className="flex h-full w-[236px] shrink-0 flex-col gap-2.5 overflow-y-auto overscroll-contain border-r border-line bg-surface/80 p-3"
    >
      <section data-rail-tasks className="rounded-xl border border-line bg-panel/70 p-3">
        <div className="mb-2 flex items-center gap-1.5">
          <span className="h-1.5 w-1.5 rounded-full bg-accent" aria-hidden="true" />
          <span className="text-[10px] font-semibold uppercase tracking-[0.12em] text-muted">
            Tasks
          </span>
          {tasks.length ? (
            <span className="ml-auto font-mono text-[10px] tabular-nums text-faint">
              {tasks.filter((task) => task.status === 'completed').length}/{tasks.length}
            </span>
          ) : null}
        </div>
        {tasks.length ? (
          <ul className="space-y-1.5">
            {tasks.map((task) => (
              <li key={task.id} className="flex min-w-0 items-start gap-1.5 text-[12px] leading-[1.45]">
                {task.status === 'completed' ? (
                  <Check className="mt-0.5 h-3 w-3 shrink-0 text-ok" aria-hidden="true" />
                ) : task.status === 'in_progress' ? (
                  <span
                    className="mt-[5px] h-1.5 w-1.5 shrink-0 animate-pulse rounded-full bg-accent motion-reduce:animate-none"
                    aria-hidden="true"
                  />
                ) : (
                  <Circle className="mt-0.5 h-2.5 w-2.5 shrink-0 text-faint" aria-hidden="true" />
                )}
                <span
                  className={
                    task.status === 'completed'
                      ? 'min-w-0 break-words text-faint'
                      : 'min-w-0 break-words text-muted'
                  }
                >
                  {task.title}
                </span>
              </li>
            ))}
          </ul>
        ) : (
          <p className="flex items-center gap-1.5 text-[11.5px] text-faint">
            <Sparkles className="h-3 w-3" aria-hidden="true" />
            No tasks on this turn yet.
          </p>
        )}
      </section>

      <section data-rail-watchers className="rounded-xl border border-line bg-panel/70 p-3">
        <button
          type="button"
          onClick={() => onOpenWatchers?.()}
          disabled={!onOpenWatchers}
          title="Open the watcher workspace"
          className="mb-2 flex w-full items-center gap-1.5 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-default"
        >
          <Eye className="h-3 w-3 text-accent" aria-hidden="true" />
          <span className="text-[10px] font-semibold uppercase tracking-[0.12em] text-muted">
            Watchers
          </span>
          {watchers.length ? (
            <span className="ml-auto font-mono text-[10px] tabular-nums text-faint">
              {watchers.filter((row) => row.enabled).length}/{watchers.length}
            </span>
          ) : null}
        </button>
        {watchers.length ? (
          <ul className="space-y-1.5">
            {watchers.map((row) => {
              const tone = watcherTone(row);
              const dot =
                tone === 'err'
                  ? 'bg-err'
                  : tone === 'accent'
                    ? 'animate-pulse bg-accent motion-reduce:animate-none'
                    : tone === 'warn'
                      ? 'bg-warn'
                      : tone === 'ok'
                        ? 'bg-ok'
                        : 'bg-faint';
              return (
                <li key={row.profile.id} className="min-w-0">
                  <button
                    type="button"
                    onClick={() => onOpenWatchers?.(row.profile.id)}
                    disabled={!onOpenWatchers}
                    title={`${row.profile.name} \u00b7 ${watcherDetail(row)}`}
                    className="flex w-full min-w-0 items-start gap-1.5 rounded px-0.5 py-0.5 text-left transition-colors hover:bg-raised/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-default"
                  >
                    <span className={`mt-[5px] h-1.5 w-1.5 shrink-0 rounded-full ${dot}`} aria-hidden="true" />
                    <span className="min-w-0 flex-1">
                      <span className="block truncate text-[12px] leading-[1.45] text-muted">
                        {row.profile.name}
                      </span>
                      <span className="block truncate font-mono text-[10px] leading-4 text-faint">
                        {watcherDetail(row)}
                      </span>
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
        ) : (
          <p className="text-[11.5px] leading-4 text-faint">
            No watchers on this project.
          </p>
        )}
      </section>

      <section data-rail-blueprint className="rounded-xl border border-line bg-panel/70 p-3">
        <div className="mb-2 flex items-center gap-1.5">
          <ListChecks className="h-3 w-3 text-accent" aria-hidden="true" />
          <span className="text-[10px] font-semibold uppercase tracking-[0.12em] text-muted">
            Blueprint State
          </span>
        </div>
        <p className="font-mono text-[11.5px] tabular-nums text-muted">
          {steps} step{steps === 1 ? '' : 's'} {'\u00b7'} {callers} caller{callers === 1 ? '' : 's'}
        </p>
        {drafts.length ? (
          <div className="mt-2">
            <div className="font-mono text-[9.5px] uppercase tracking-[0.1em] text-faint">
              Drafts
            </div>
            <ul className="mt-1 space-y-0.5">
              {drafts.slice(0, 6).map((draft) => (
                <li key={draft.id} className="truncate text-[11.5px] text-muted" title={draft.name}>
                  {draft.name}()
                </li>
              ))}
              {drafts.length > 6 ? (
                <li className="font-mono text-[10px] text-faint">+{drafts.length - 6} more</li>
              ) : null}
            </ul>
          </div>
        ) : (
          <p className="mt-1.5 text-[11.5px] text-faint">No drafts yet.</p>
        )}
        <button
          type="button"
          onClick={onInspect}
          disabled={!onInspect || inspecting}
          className="mt-2.5 inline-flex w-full items-center justify-center gap-1.5 rounded-lg border border-line bg-surface px-2 py-1 text-[11.5px] font-medium text-muted transition-colors hover:border-accent/40 hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-60"
        >
          {inspecting ? (
            <Loader2 className="h-3 w-3 animate-spin motion-reduce:animate-none" aria-hidden="true" />
          ) : (
            <ShieldAlert className="h-3 w-3 text-accent" aria-hidden="true" />
          )}
          {issueCount === null
            ? 'Inspect Blueprint'
            : issueCount === 0
              ? 'Blueprint ready'
              : `${issueCount} issue${issueCount === 1 ? '' : 's'}`}
        </button>
      </section>
    </aside>
  );
}
