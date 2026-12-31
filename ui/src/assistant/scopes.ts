/**
 * Pure derivation of sealed Execution Scopes. One assistant turn equals one batch
 * of work; its event rows form the trace and the prose reply sits outside it.
 */
import type { ActionChip, ActionChipStatus } from './actions';
import type { Turn } from './AssistantProvider';
import type { AgentEventView, AssistantMessageStatus } from '../types/index';
import {
  hasUnresolvedFailures,
  scopeEventSteps,
  scopeTasks,
  scopeToolSummary,
  toolCategory,
  type ScopeTask,
} from './agentEvents';
import { deriveScopeStop, type ScopeStop } from './stopReason';

/** Sealed scopes are immutable history; open scopes can still grow. */
export type ExecutionScopeState = 'open' | 'sealed';

/** What the scope header says the batch is doing. */
export type ExecutionScopePhase = 'working' | 'needs-approval' | 'complete' | 'issues';

/** Everything the drawer needs to draw one scope header and footer. */
export interface ExecutionScopeMeta {
  /** Durable scope id `s<assistantSeq>`, rendered as `#sN`. */
  id: string;
  state: ExecutionScopeState;
  phase: ExecutionScopePhase;
  /** Header summary, e.g. `Used 4 Discover, Blueprint, Search`. */
  summary: string;
  /** Accessible name for the section. */
  title: string;
  /** Footer line, sealed or live. */
  footer: string;
  /** Sealed stop reason detail, when the scope carried events. */
  stop?: ScopeStop;
  /** Completed tasks out of the total, when the task manager was used. */
  tasksDone: number;
  tasksTotal: number;
}

const PHASE_TITLE: Record<ExecutionScopePhase, string> = {
  working: 'Execution Scope \u00b7 Working',
  'needs-approval': 'Execution Scope \u00b7 Needs approval',
  complete: 'Execution Scope \u00b7 Task complete',
  issues: 'Execution Scope \u00b7 Issues',
};

const PHASE_FOOTER: Record<ExecutionScopePhase, string> = {
  working: 'Scope open \u00b7 Working',
  'needs-approval': 'Scope open \u00b7 Waiting for approval',
  complete: 'Scope sealed \u00b7 Exited',
  issues: 'Scope sealed \u00b7 Exited',
};

/** Only these statuses keep a scope open; everything else is terminal. */
export function isScopeOpen(status: ActionChipStatus): boolean {
  return status === 'queued' || status === 'running' || status === 'confirmation-required';
}

/** Pending approval outranks running work. */
export function executionScopePhase(statuses: readonly ActionChipStatus[]): ExecutionScopePhase {
  if (statuses.includes('confirmation-required')) return 'needs-approval';
  if (statuses.some((status) => status === 'queued' || status === 'running')) return 'working';
  if (statuses.some((status) => status === 'failed' || status === 'cancelled')) return 'issues';
  return 'complete';
}

/** True when an event list contains actual work, not just a one-step prose answer. */
export function hasScopeWork(events: readonly AgentEventView[] | undefined): boolean {
  return Boolean(
    Array.isArray(events) && events.some((event) =>
      [
        'ActionProposed',
        'Observation',
        'ActionFailed',
        'PermissionAsked',
        'Diagnostics',
        'ThoughtStarted',
        'ThoughtDelta',
        'ThoughtCompleted',
        'TasksUpdated',
        'CompactionQueued',
        'CompactionStarted',
        'CompactionCompleted',
        'CompactionFailed',
      ].includes(event.kind)
    )
  );
}

/** Pending approvals are those asked and not yet answered. */
function pendingApproval(events: readonly AgentEventView[]): boolean {
  const asked = new Set<string>();
  const replied = new Set<string>();
  for (const event of events) {
    if (event.kind === 'PermissionAsked' && event.callId) asked.add(event.callId);
    if (event.kind === 'PermissionReplied' && event.callId) replied.add(event.callId);
  }
  for (const call of asked) {
    if (!replied.has(call)) return true;
  }
  return false;
}

/** True when an archived turn can no longer produce events; its scope is sealed. */
export function isTurnTerminal(status: AssistantMessageStatus | undefined): boolean {
  return (
    status === 'complete' ||
    status === 'interrupted' ||
    status === 'cancelled' ||
    status === 'error' ||
    status === 'failed'
  );
}

/** Builds one scope's metadata from its durable event rows.
 *
 * `terminal` comes from the archived turn status: an interrupted or complete
 * turn is sealed even when its ScopeSealed row never arrived (crash, kill,
 * aborted fetch), so no spinner survives a reload.
 */
export function executionScopeEventMeta(
  events: readonly AgentEventView[],
  id: string,
  terminal = false,
  status?: AssistantMessageStatus
): ExecutionScopeMeta {
  const sealed = terminal || events.some((event) => event.kind === 'ScopeSealed');
  const steps = scopeEventSteps(events, sealed);
  const tasks = scopeTasks(events);
  const summary = scopeToolSummary(events);
  const stop = deriveScopeStop(events, { terminal, status });
  const failed =
    stop.attention ||
    hasUnresolvedFailures(events) ||
    events.some((event) => event.kind === 'Diagnostics' && event.payload.ok === false);
  const phase: ExecutionScopePhase = pendingApproval(events)
    ? 'needs-approval'
    : !sealed
      ? 'working'
      : failed
        ? 'issues'
        : 'complete';
  return {
    id: id.trim() || 's1',
    state: sealed ? 'sealed' : 'open',
    phase,
    summary:
      summary.used > 0
        ? `Used ${summary.used} ${summary.categories}`
        : steps.length
          ? `Used ${steps.length} step${steps.length === 1 ? '' : 's'}`
          : 'Execution Scope',
    title: PHASE_TITLE[phase],
    footer: sealed ? stop.footer : PHASE_FOOTER[phase],
    ...(sealed ? { stop } : {}),
    tasksDone: tasks.filter((task) => task.status === 'completed').length,
    tasksTotal: tasks.length,
  };
}

/** Builds one scope's metadata from its action chips and durable id. */
export function executionScopeMeta(chips: readonly ActionChip[], id: string): ExecutionScopeMeta {
  const statuses = chips.map((chip) => chip.status);
  const phase = executionScopePhase(statuses);
  const open = statuses.some(isScopeOpen);
  const categories: string[] = [];
  for (const chip of chips) {
    const category = toolCategory(`${chip.envelope.verb}.${chip.envelope.action}`);
    if (!categories.includes(category)) categories.push(category);
  }
  return {
    id: id.trim() || 's1',
    state: open ? 'open' : 'sealed',
    phase,
    summary: chips.length ? `Used ${chips.length} ${categories.join(', ')}` : 'Execution Scope',
    title: PHASE_TITLE[phase],
    footer: PHASE_FOOTER[phase],
    tasksDone: 0,
    tasksTotal: 0,
  };
}

/** Returns a new collapsed-id set with one scope flipped. */
export function toggleCollapsedScope(
  collapsed: ReadonlySet<number>,
  turnId: number
): Set<number> {
  const next = new Set(collapsed);
  if (next.has(turnId)) next.delete(turnId);
  else next.add(turnId);
  return next;
}

/** A reply bubble renders only once it has text; an empty working turn stays scope-only. */
export function showsReplyBubble(content: string): boolean {
  return content.trim().length > 0;
}

/** Latest task list across the conversation, for the tasks sticker beside the panel. */
export function latestTasks(turns: readonly Turn[]): ScopeTask[] {
  for (let index = turns.length - 1; index >= 0; index -= 1) {
    const turn = turns[index];
    if (turn.role !== 'assistant') continue;
    const sealed = isTurnTerminal(turn.status);
    const tasks = scopeTasks(turn.events, sealed);
    if (tasks.length) return tasks;
  }
  return [];
}

/** Derives one scope per assistant batch, in render order. */export function executionScopes(turns: readonly Turn[]): Map<number, ExecutionScopeMeta> {
  const scopes = new Map<number, ExecutionScopeMeta>();
  let ordinal = 0;
  for (const turn of turns) {
    if (
      turn.role !== 'assistant' ||
      (!turn.actions?.length && !hasScopeWork(turn.events))
    ) {
      continue;
    }
    ordinal += 1;
    const seq =
      typeof turn.seq === 'number' && Number.isFinite(turn.seq) && turn.seq > 0
        ? Math.trunc(turn.seq)
        : ordinal;
    const id = `s${seq}`;
    const meta = turn.events?.length
      ? executionScopeEventMeta(turn.events, id, isTurnTerminal(turn.status), turn.status)
      : executionScopeMeta(turn.actions ?? [], id);
    scopes.set(turn.id, meta);
  }
  return scopes;
}
