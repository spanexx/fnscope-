/**
 * Pure derivation of sealed Execution Scopes. One assistant turn equals one batch of
 * work: its action chips are the step rows inside the scope, and the prose reply sits
 * outside it. A scope seals once no chip is queued, running or waiting for approval.
 */
import type { ActionChip, ActionChipStatus } from './actions';
import type { Turn } from './AssistantProvider';
import type { AgentEventView } from '../lib/types';
import { scopeEventSteps } from './agentEvents';

/** Sealed scopes are immutable history; open scopes can still grow. */
export type ExecutionScopeState = 'open' | 'sealed';

/** What the scope header says the batch is doing. */
export type ExecutionScopePhase = 'working' | 'needs-approval' | 'complete' | 'issues';

/** Everything the drawer needs to draw one scope header and footer. */
export interface ExecutionScopeMeta {
  /** Durable scope id `s<assistantSeq>`, rendered as `#sN`; never renumbers. */
  id: string;
  state: ExecutionScopeState;
  phase: ExecutionScopePhase;
  /** Header line, e.g. `Execution Scope \u00b7 Task complete`. */
  title: string;
  /** Footer line, sealed or live. */
  footer: string;
  /** Total step rows in the batch. */
  steps: number;
  /** Steps that already produced an outcome. */
  settled: number;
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

/**
 * Pending approval outranks running work: the scope is waiting on the user, and the
 * consent card must stay inside the open scope until it is answered.
 */
export function executionScopePhase(statuses: readonly ActionChipStatus[]): ExecutionScopePhase {
  if (statuses.includes('confirmation-required')) return 'needs-approval';
  if (statuses.some((status) => status === 'queued' || status === 'running')) return 'working';
  if (statuses.some((status) => status === 'failed' || status === 'cancelled')) return 'issues';
  return 'complete';
}

/** True when an event list contains actual work, not just a one-step prose answer. */
export function hasScopeWork(events: readonly AgentEventView[] | undefined): boolean {
  return Boolean(
    events?.some((event) =>
      ['ActionProposed', 'Observation', 'ActionFailed', 'PermissionAsked', 'Diagnostics'].includes(
        event.kind
      )
    )
  );
}

/** Builds one scope's metadata from its durable event rows. */
export function executionScopeEventMeta(
  events: readonly AgentEventView[],
  id: string
): ExecutionScopeMeta {
  const steps = scopeEventSteps(events);
  const sealed = events.some((event) => event.kind === 'ScopeSealed');
  const asked = events.some((event) => event.kind === 'PermissionAsked');
  const replied = events.some((event) => event.kind === 'PermissionReplied');
  const failed = events.some(
    (event) =>
      event.kind === 'ActionFailed' ||
      (event.kind === 'Diagnostics' && event.payload.ok === false)
  );
  const phase: ExecutionScopePhase = asked && !replied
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
    title: PHASE_TITLE[phase],
    footer: PHASE_FOOTER[phase],
    steps: steps.length,
    settled: sealed ? steps.length : steps.filter((step) => step.state === 'done').length,
  };
}

/** Builds one scope's metadata from its steps and its durable id. */
export function executionScopeMeta(
  chips: readonly ActionChip[],
  id: string
): ExecutionScopeMeta {
  const statuses = chips.map((chip) => chip.status);
  const phase = executionScopePhase(statuses);
  const open = statuses.some(isScopeOpen);
  return {
    id: id.trim() || 's1',
    state: open ? 'open' : 'sealed',
    phase,
    title: PHASE_TITLE[phase],
    footer: PHASE_FOOTER[phase],
    steps: chips.length,
    settled: statuses.filter((status) => !isScopeOpen(status)).length,
  };
}

/**
 * Returns a new collapsed-id set with one scope flipped. Collapse state is keyed by
 * turn id so a scope keeps its open/closed state while chips settle or hydrate.
 */
export function toggleCollapsedScope(
  collapsed: ReadonlySet<number>,
  turnId: number
): Set<number> {
  const next = new Set(collapsed);
  if (next.has(turnId)) next.delete(turnId);
  else next.add(turnId);
  return next;
}

/**
 * Derives one scope per assistant batch, in render order.
 *
 * The id is `s<assistantSeq>`, so `#s2` always belongs to reply `#m2` and never
 * renumbers when older turns are hidden or the drawer hydrates. A local turn that has
 * not been archived yet falls back to its ordinal for one render.
 */
export function executionScopes(turns: readonly Turn[]): Map<number, ExecutionScopeMeta> {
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
    scopes.set(
      turn.id,
      turn.actions?.length
        ? executionScopeMeta(turn.actions, id)
        : executionScopeEventMeta(turn.events ?? [], id)
    );
  }
  return scopes;
}
