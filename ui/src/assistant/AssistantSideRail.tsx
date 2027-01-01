import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Check,
  ChevronDown,
  ChevronUp,
  Circle,
  Eye,
  ListChecks,
  Loader2,
  ShieldAlert,
  Sparkles,
  Users,
} from 'lucide-react';
import { fetchAgentSessions, fetchScopeWatchers } from '../api';
import {
  canPollInBackground,
  isActiveSessionStatus,
  pollIntervalMs,
} from '../state/polling';
import type { AgentSessionView, DraftFnRecord, WatcherScopeView } from '../types/index';
import ActiveSubagents from './ActiveSubagents';
import AssistantRailResizer, { useAssistantRailWidth } from './AssistantRailResizer';
import { useAssistant } from './AssistantProvider';
import { latestTasks } from './scopes';
import { scrollEdges, watcherRailSummary } from './sideRail';
import { subagentRailSummary } from './subagentRail';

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

interface RailScrollProps {
  children: React.ReactNode;
  className?: string;
}

/**
 * Bounded internal scroller for a rail section. Scrollbars stay hidden and a
 * short animated edge arrow appears only while more content exists that way.
 */
function RailScroll({ children, className = '' }: RailScrollProps) {
  const ref = useRef<HTMLDivElement | null>(null);
  const [edges, setEdges] = useState({ up: false, down: false });

  const update = useCallback(() => {
    const el = ref.current;
    if (!el) return;
    const next = scrollEdges(el.scrollTop, el.clientHeight, el.scrollHeight);
    setEdges((prev) => (prev.up === next.up && prev.down === next.down ? prev : next));
  }, []);

  useEffect(() => {
    const el = ref.current;
    if (!el) return undefined;
    update();
    el.addEventListener('scroll', update, { passive: true });
    window.addEventListener('resize', update);
    const observer =
      typeof ResizeObserver !== 'undefined' ? new ResizeObserver(update) : null;
    observer?.observe(el);
    for (const child of Array.from(el.children)) observer?.observe(child);
    const mutations =
      typeof MutationObserver !== 'undefined' ? new MutationObserver(update) : null;
    mutations?.observe(el, { childList: true, subtree: true, characterData: true });
    return () => {
      el.removeEventListener('scroll', update);
      window.removeEventListener('resize', update);
      observer?.disconnect();
      mutations?.disconnect();
    };
  }, [update]);

  return (
    <div className={`relative flex min-h-0 flex-col ${className}`}>
      <div
        ref={ref}
        data-rail-scroll
        onScroll={update}
        className="min-h-0 flex-1 overflow-y-auto overscroll-contain [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
      >
        {children}
      </div>
      {edges.up ? (
        <div
          data-rail-scroll-hint="up"
          aria-hidden="true"
          className="pointer-events-none absolute inset-x-0 top-0 flex h-5 items-start justify-center bg-gradient-to-b from-panel/95 via-panel/55 to-transparent"
        >
          <ChevronUp className="h-3 w-3 animate-bounce text-accent motion-reduce:animate-none" />
        </div>
      ) : null}
      {edges.down ? (
        <div
          data-rail-scroll-hint="down"
          aria-hidden="true"
          className="pointer-events-none absolute inset-x-0 bottom-0 flex h-5 items-end justify-center bg-gradient-to-t from-panel/95 via-panel/55 to-transparent"
        >
          <ChevronDown className="h-3 w-3 animate-bounce text-accent motion-reduce:animate-none" />
        </div>
      ) : null}
    </div>
  );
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
  const { scope, turns, inspection, busy } = useAssistant();
  const railWidth = useAssistantRailWidth();
  const tasks = useMemo(() => latestTasks(turns), [turns]);
  const [watchers, setWatchers] = useState<WatcherScopeView[]>([]);
  const watcherSummary = useMemo(() => watcherRailSummary(watchers), [watchers]);
  const [sessions, setSessions] = useState<AgentSessionView[]>([]);
  const subagentSummary = useMemo(
    () => subagentRailSummary(sessions, turns),
    [sessions, turns]
  );
  const scopeId = scope?.id ?? null;
  const compatibility = scope?.compatibility === true;
  const sessionsLive =
    busy || sessions.some((row) => isActiveSessionStatus(row.status));
  const watchersLive = busy || watchers.some((row) => Boolean(row.countdown));

  useEffect(() => {
    setSessions([]);
    setWatchers([]);
  }, [scopeId, compatibility]);

  useEffect(() => {
    if (!scope || compatibility) return undefined;
    const controller = new AbortController();
    const load = () => {
      if (!canPollInBackground()) return;
      fetchAgentSessions(scope, controller.signal)
        .then((rows) => {
          if (!controller.signal.aborted) setSessions(rows);
        })
        .catch(() => {
          if (!controller.signal.aborted) setSessions([]);
        });
    };
    load();
    const timer = window.setInterval(load, pollIntervalMs(sessionsLive));
    const onVisibility = () => {
      if (!document.hidden) load();
    };
    window.addEventListener('fnscope:watcher-run', load);
    document.addEventListener('visibilitychange', onVisibility);
    return () => {
      controller.abort();
      window.clearInterval(timer);
      window.removeEventListener('fnscope:watcher-run', load);
      document.removeEventListener('visibilitychange', onVisibility);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scopeId, compatibility, sessionsLive]);

  useEffect(() => {
    if (!scope || compatibility) return undefined;
    const controller = new AbortController();
    const load = () => {
      if (!canPollInBackground()) return;
      fetchScopeWatchers(scope, controller.signal)
        .then((rows) => {
          if (!controller.signal.aborted) setWatchers(rows);
        })
        .catch(() => {
          if (!controller.signal.aborted) setWatchers([]);
        });
    };
    load();
    const timer = window.setInterval(load, pollIntervalMs(watchersLive));
    const onVisibility = () => {
      if (!document.hidden) load();
    };
    window.addEventListener('fnscope:watcher-run', load);
    document.addEventListener('visibilitychange', onVisibility);
    return () => {
      controller.abort();
      window.clearInterval(timer);
      window.removeEventListener('fnscope:watcher-run', load);
      document.removeEventListener('visibilitychange', onVisibility);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scopeId, compatibility, watchersLive]);

  const issueCount = inspection?.issues.length ?? null;

  return (
    <>
      <aside
        data-assistant-rail
        aria-label="Assistant side rail"
        style={{ width: railWidth.width, maxWidth: 'calc(100% - 280px)' }}
        className="flex h-full w-[236px] min-w-0 shrink-0 flex-col gap-2.5 overflow-y-auto overscroll-contain border-r border-line bg-surface/80 p-3 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
      >
      <section
        data-rail-tasks
        className="flex max-h-[196px] min-h-0 shrink-0 flex-col rounded-xl border border-line bg-panel/70 p-3"
      >
        <div className="mb-2 flex shrink-0 items-center gap-1.5">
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
        <RailScroll className="flex-1">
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
        </RailScroll>
      </section>

      {subagentSummary.hasSubagents ? (
        <section
          data-rail-subagents
          className="flex max-h-[184px] min-h-0 shrink-0 flex-col rounded-xl border border-line bg-panel/70 p-3"
        >
          <div className="mb-2 flex shrink-0 items-center gap-1.5">
            <Users className="h-3 w-3 text-accent" aria-hidden="true" />
            <span className="text-[10px] font-semibold uppercase tracking-[0.12em] text-muted">
              Active subagents
            </span>
            <span
              data-rail-subagents-count
              className="ml-auto font-mono text-[10px] tabular-nums text-faint"
            >
              {subagentSummary.activeCount}
            </span>
          </div>
          <RailScroll className="flex-1">
            <ActiveSubagents summary={subagentSummary} />
          </RailScroll>
        </section>
      ) : null}

      <section
        data-rail-watchers
        className="flex max-h-[204px] min-h-0 shrink-0 flex-col rounded-xl border border-line bg-panel/70 p-3"
      >
        <button
          type="button"
          onClick={() => onOpenWatchers?.()}
          disabled={!onOpenWatchers}
          title="Open the watcher workspace"
          className="mb-2 flex w-full shrink-0 items-center gap-1.5 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-default"
        >
          <Eye className="h-3 w-3 text-accent" aria-hidden="true" />
          <span className="text-[10px] font-semibold uppercase tracking-[0.12em] text-muted">
            Watchers
          </span>
          {watcherSummary.total ? (
            <span className="ml-auto font-mono text-[10px] tabular-nums text-faint">
              {watcherSummary.enabledCount}/{watcherSummary.total}
            </span>
          ) : null}
        </button>
        <RailScroll className="flex-1">
          {watcherSummary.visible.length ? (
            <ul className="space-y-1.5">
              {watcherSummary.visible.map((row) => {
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
          ) : watcherSummary.total ? (
            <p className="text-[11.5px] leading-4 text-faint">No enabled watchers.</p>
          ) : (
            <p className="text-[11.5px] leading-4 text-faint">
              No watchers on this project.
            </p>
          )}
        </RailScroll>
        {watcherSummary.disabledCount > 0 ? (
          <button
            type="button"
            data-rail-watchers-enable-hint
            onClick={() => onOpenWatchers?.()}
            disabled={!onOpenWatchers}
            title={`${watcherSummary.disabledCount} watcher${watcherSummary.disabledCount === 1 ? '' : 's'} off \u2014 open Watchers to enable`}
            className="mt-1.5 flex w-full shrink-0 items-center gap-1.5 rounded px-0.5 py-0.5 text-left text-[10.5px] text-faint transition-colors hover:bg-raised/60 hover:text-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-default"
          >
            <Eye className="h-3 w-3 shrink-0 text-accent" aria-hidden="true" />
            <span className="min-w-0 truncate">
              {watcherSummary.disabledCount} off {'\u00b7'} open Watchers to enable
            </span>
          </button>
        ) : null}
      </section>

      <section
        data-rail-blueprint
        className="flex max-h-[212px] min-h-0 shrink-0 flex-col rounded-xl border border-line bg-panel/70 p-3"
      >
        <div className="mb-2 flex shrink-0 items-center gap-1.5">
          <ListChecks className="h-3 w-3 text-accent" aria-hidden="true" />
          <span className="text-[10px] font-semibold uppercase tracking-[0.12em] text-muted">
            Blueprint State
          </span>
        </div>
        <RailScroll className="flex-1">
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
        </RailScroll>
        <button
          type="button"
          onClick={onInspect}
          disabled={!onInspect || inspecting}
          className="mt-2.5 inline-flex w-full shrink-0 items-center justify-center gap-1.5 rounded-lg border border-line bg-surface px-2 py-1 text-[11.5px] font-medium text-muted transition-colors hover:border-accent/40 hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-60"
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
      <AssistantRailResizer width={railWidth.width} handlers={railWidth.handlers} />
    </>
  );
}
