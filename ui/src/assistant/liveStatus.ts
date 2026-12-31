/**
 * Pure projection from the assistant's live turn to the one status line shown by
 * the floating Live Operator and its collapsed badge. No DOM, no timers: callers
 * pass `now`, so the ticker is testable and both surfaces cannot disagree.
 */
import type { Turn } from './AssistantProvider';
import {
  scopeEventSteps,
  scopeTasks,
  type ScopeEventStep,
  type ScopeTask,
} from './agentEvents';
import { executionScopeEventMeta, isTurnTerminal } from './scopes';
import type { ScopeStop } from './stopReason';

/** What the live ticker is reporting. */
export type LivePhase = 'working' | 'approval' | 'complete' | 'issues';

/** Everything the bar, the badge and the mini-peek need for one active scope. */
export interface LiveStatus {
  /** Turn id in the assistant thread, used to open the drawer at the right place. */
  turnId: number;
  /** Durable scope id `s<assistantSeq>`, rendered as `#sN`. */
  scopeId: string;
  phase: LivePhase;
  sealed: boolean;
  /** Epoch milliseconds of the `ScopeSealed` row; null when it never sealed. */
  sealedAt: number | null;
  tasks: ScopeTask[];
  done: number;
  total: number;
  /** Latest resolved rows, oldest first, for the mini-peek timeline. */
  recent: ScopeEventStep[];
  /** Ticker text, e.g. `Tasks 1/6 · Blueprint listSchemas…`. */
  label: string;
  /** Short text for the attached badge on the collapsed circular button. */
  badge: string;
  /** Sealed stop reason, when the scope carried events. */
  stop?: ScopeStop;
}

/** How long a sealed status stays visible before the surface returns to idle. */
export const COMPLETION_HOLD_MS = 6000;

/** Newest rows kept in the mini-peek. */
const RECENT_LIMIT = 4;

/** One line of prose, clipped so the ticker never wraps the bar. */
function clip(value: string | undefined, max = 72): string {
  const clean = (value ?? '').replace(/\s+/g, ' ').trim();
  if (!clean) return '';
  return clean.length > max ? `${clean.slice(0, max - 1)}\u2026` : clean;
}

/** First non-empty line of a multi-line thought or preview. */
function firstLine(value: string | undefined): string {
  if (!value) return '';
  const line = value.split('\n').find((entry) => entry.trim()) ?? '';
  return clip(line);
}

/** Milestone time of the seal row, or null when it never arrived. */
function sealedAt(events: readonly { kind: string; createdAt: string }[]): number | null {
  for (let index = events.length - 1; index >= 0; index -= 1) {
    if (events[index].kind !== 'ScopeSealed') continue;
    const parsed = Date.parse(events[index].createdAt);
    return Number.isFinite(parsed) ? parsed : null;
  }
  return null;
}

/**
 * Derives the live status from the newest assistant turn that carries events.
 *
 * Returns null when nothing has run, so the HUD renders neither spinner nor
 * empty ticker for a fresh conversation.
 */
export function deriveLiveStatus(turns: readonly Turn[], now: number): LiveStatus | null {
  for (let index = turns.length - 1; index >= 0; index -= 1) {
    const turn = turns[index];
    if (turn.role !== 'assistant' || !turn.events?.length) continue;
    const seq =
      typeof turn.seq === 'number' && Number.isFinite(turn.seq) && turn.seq > 0
        ? Math.trunc(turn.seq)
        : null;
    if (seq === null) continue;

    const events = turn.events;
    const scopeId = `s${seq}`;
    const meta = executionScopeEventMeta(events, scopeId, isTurnTerminal(turn.status), turn.status);
    const sealed = meta.state === 'sealed';
    const tasks = scopeTasks(events, sealed);
    const steps = scopeEventSteps(events, sealed);
    const done = tasks.filter((task) => task.status === 'completed').length;
    const total = tasks.length;
    const recent = steps.slice(-RECENT_LIMIT);

    const approval = [...steps].reverse().find((step) => step.state === 'approval');
    const working = [...steps].reverse().find((step) => step.state === 'working');
    const thought = [...steps]
      .reverse()
      .find((step) => step.kind === 'ThoughtStarted' && step.state === 'working');
    const elapsed = thought?.startedAt
      ? Math.max(0, Math.round((now - thought.startedAt) / 1000))
      : 0;
    const inProgress = tasks.find((task) => task.status === 'in_progress')?.title;
    const rawAction =
      firstLine(working?.detail) ||
      firstLine(working?.label) ||
      firstLine(inProgress) ||
      firstLine(thought?.detail);
    // `Thought` alone adds nothing to a line that already starts with it.
    const currentAction = rawAction === 'Thought' ? '' : rawAction;

    let phase: LivePhase = 'working';
    let label: string;
    let badge: string;
    if (approval) {
      phase = 'approval';
      const target =
        approval.resources?.[0] || firstLine(approval.detail) || clip(approval.label, 48);
      label = target ? `Waiting for approval \u00b7 ${target}` : 'Waiting for approval';
      badge = 'Approval';
    } else if (sealed) {
      const failed = meta.phase === 'issues';
      phase = failed ? 'issues' : 'complete';
      const stopLine = meta.stop?.attention ? meta.stop.footer : '';
      label = failed
        ? clip(stopLine || 'Needs attention')
        : total > 0
          ? `Done \u00b7 ${done}/${total} tasks`
          : 'Done';
      badge = failed ? 'Needs attention' : total > 0 ? `Done ${done}/${total}` : 'Done';
    } else if (total > 0) {
      label = `Tasks ${done}/${total}${currentAction ? ` \u00b7 ${currentAction}` : ''}`;
      badge = `Tasks ${done}/${total}`;
    } else if (thought) {
      label = `Thought ${elapsed}s${currentAction ? ` \u00b7 ${currentAction}` : ''}`;
      badge = `Thought ${elapsed}s`;
    } else {
      label = `Working${currentAction ? ` \u00b7 ${currentAction}` : ''}`;
      badge = 'Working';
    }

    return {
      turnId: turn.id,
      scopeId,
      phase,
      sealed,
      sealedAt: sealed ? sealedAt(events) : null,
      tasks,
      done,
      total,
      recent,
      label,
      badge,
      ...(meta.stop ? { stop: meta.stop } : {}),
    };
  }
  return null;
}

/**
 * True while the status should stay on screen: always for an open scope, and for
 * `COMPLETION_HOLD_MS` after the seal so the outcome is readable.
 */
export function liveStatusVisible(
  status: LiveStatus | null,
  now: number,
  holdMs = COMPLETION_HOLD_MS
): boolean {
  if (!status) return false;
  if (!status.sealed) return true;
  if (status.sealedAt === null) return false;
  const age = now - status.sealedAt;
  return age >= 0 && age < holdMs;
}
