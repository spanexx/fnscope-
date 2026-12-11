/**
 * Pure derivation of sealed Execution Scopes. One assistant turn equals one batch of
 * work: its action chips are the step rows inside the scope, and the prose reply sits
 * outside it. A scope seals once no chip is queued, running or waiting for approval.
 */
import type { ActionChip, ActionChipStatus } from './actions';
import type { Turn } from './AssistantProvider';

/** Sealed scopes are immutable history; open scopes can still grow. */
export type ExecutionScopeState = 'open' | 'sealed';

/** What the scope header says the batch is doing. */
export type ExecutionScopePhase = 'working' | 'needs-approval' | 'complete' | 'issues';

/** Everything the drawer needs to draw one scope header and footer. */
export interface ExecutionScopeMeta {
  /** 1-based scope number, rendered as `#sN`. */
  number: number;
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

/** Builds one scope's metadata from its steps and its 1-based position. */
export function executionScopeMeta(
  chips: readonly ActionChip[],
  number: number
): ExecutionScopeMeta {
  const statuses = chips.map((chip) => chip.status);
  const phase = executionScopePhase(statuses);
  const open = statuses.some(isScopeOpen);
  return {
    number: Math.max(1, Math.trunc(number)),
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
 * Numbers every assistant batch in render order. Turns without actions are plain
 * replies, not scopes, so they do not consume a number.
 */
export function executionScopes(turns: readonly Turn[]): Map<number, ExecutionScopeMeta> {
  const scopes = new Map<number, ExecutionScopeMeta>();
  let number = 0;
  for (const turn of turns) {
    if (turn.role !== 'assistant' || !turn.actions?.length) continue;
    number += 1;
    scopes.set(turn.id, executionScopeMeta(turn.actions, number));
  }
  return scopes;
}
