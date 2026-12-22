/**
 * Pure helpers for watching one delegated child scope (`s<parent>.<k>`) inside
 * the assistant drawer. Kept DOM-free so child discovery, live merging and the
 * subagent header are testable without React or a running server.
 */
import type { AgentEventView } from '../lib/types';
import { mergeEventLists } from './agentEvents';

/** Any Execution Scope id: primary `s2` or nested `s2.1`, `s2.1.1`. */
const SCOPE_ID = /^s\d+(?:\.\d+)*$/;
/** Child scope ids carry at least one dotted segment. */
const CHILD_SCOPE_ID = /^s\d+\.\d+(?:\.\d+)*$/;

function text(value: unknown): string {
  return typeof value === 'string' ? value : '';
}

function record(value: unknown): Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
}

/** Primary ancestor of any scope id: `s2.1.1` -> `s2`; null when malformed. */
export function primaryScopeOf(scopeId: string): string | null {
  const match = /^(s\d+)(?:\.\d+)*$/.exec(scopeId.trim());
  return match ? match[1] : null;
}

/** True for a child scope id (`s2.1`), false for a primary (`s2`). */
export function isChildScopeId(scopeId: string): boolean {
  return CHILD_SCOPE_ID.test(scopeId.trim());
}

/** One `task` row paired with the child scope it opens. */
export interface TaskChildHint {
  /** Step id of the task ActionProposed row (`event-<seq>`). */
  stepId: string;
  /** Child scope id: positional while running, exact once observed. */
  childId: string;
  /** Task description from the proposal args, when it carried one. */
  title: string;
}

/** Reads the user-facing task label from the proposal payload. */
function taskTitle(payload: Record<string, unknown>): string {
  const args = record(payload.args);
  const description = text(args.description).trim();
  if (description) return description;
  const prompt = text(args.prompt).trim();
  if (prompt) return prompt.slice(0, 60);
  // Older persisted rows only keep the preview string; parse it before giving up.
  const preview = text(payload.argsPreview);
  if (!preview) return '';
  try {
    const parsed = record(JSON.parse(preview));
    const parsedDescription = text(parsed.description).trim();
    if (parsedDescription) return parsedDescription;
    return text(parsed.prompt).trim().slice(0, 60);
  } catch {
    return '';
  }
}

/**
 * Pairs each `task` ActionProposed row with the child scope it opens. The k-th
 * task call of `s2` is `s2.k` while it runs; a later Observation may name the
 * exact id, which wins over the positional guess.
 */
export function taskChildHints(
  parentScopeId: string,
  events: readonly AgentEventView[]
): TaskChildHint[] {
  const parent = parentScopeId.trim();
  if (!SCOPE_ID.test(parent)) return [];
  const proposals: Array<{ stepId: string; childId: string; title: string; callId: string }> = [];
  for (const event of events) {
    if (event.kind !== 'ActionProposed') continue;
    const payload = record(event.payload);
    if (text(payload.tool) !== 'task') continue;
    proposals.push({
      stepId: `event-${event.seq}`,
      childId: `${parent}.${proposals.length + 1}`,
      title: taskTitle(payload),
      callId: event.callId ?? '',
    });
  }
  const observed = new Map<string, string>();
  for (const event of events) {
    if (event.kind !== 'Observation' || !event.callId) continue;
    const childId = text(record(event.payload).childScopeId);
    if (childId) observed.set(event.callId, childId);
  }
  return proposals.map((proposal) => ({
    stepId: proposal.stepId,
    childId: observed.get(proposal.callId) ?? proposal.childId,
    title: proposal.title,
  }));
}

/**
 * Every child id worth fetching for one parent scope: task-derived candidates
 * (so a running child is known before its Observation lands) plus ids the
 * persisted payloads already named, deduped in discovery order.
 */
export function childScopeIds(
  parentScopeId: string,
  events: readonly AgentEventView[]
): string[] {
  const ids: string[] = [];
  const push = (id: string) => {
    if (id && !ids.includes(id)) ids.push(id);
  };
  for (const hint of taskChildHints(parentScopeId, events)) push(hint.childId);
  for (const event of events) push(text(record(event.payload).childScopeId));
  return ids;
}

/**
 * Appends one live child SSE frame. `ThoughtDelta` carries `seq: 0`, so the
 * merge keeps durable rows ordered and leaves transient fragments at the live
 * edge instead of hoisting them above the first step.
 */
export function mergeChildScopeEvent(
  childScopes: Record<string, AgentEventView[]> | undefined,
  childId: string,
  event: AgentEventView
): Record<string, AgentEventView[]> {
  const previous = childScopes?.[childId] ?? [];
  return {
    ...(childScopes ?? {}),
    [childId]: mergeEventLists([...previous, event], []),
  };
}

/** Overlays fetched durable child rows onto the live child buffer. */
export function mergeChildScopeEvents(
  childScopes: Record<string, AgentEventView[]> | undefined,
  childId: string,
  events: readonly AgentEventView[]
): Record<string, AgentEventView[]> {
  const previous = childScopes?.[childId] ?? [];
  return {
    ...(childScopes ?? {}),
    [childId]: mergeEventLists(previous, events),
  };
}

/** What the child view header says about the subagent. */
export type SubagentPhase = 'discovering' | 'working' | 'sealed' | 'failed';

const PHASE_LABEL: Record<SubagentPhase, string> = {
  discovering: 'Discovering',
  working: 'Working',
  sealed: 'Done',
  failed: 'Failed',
};

const FAILED_SEAL_REASONS = ['cancelled', 'step_limit', 'error', 'permission_denied'];

/** Derives the header phase; a sealed parent can no longer run a child. */
export function subagentPhase(
  events: readonly AgentEventView[] | undefined,
  parentSealed = false
): SubagentPhase {
  if (!events) return 'discovering';
  const sealedEvent = events.find((event) => event.kind === 'ScopeSealed');
  if (!parentSealed && !sealedEvent) return 'working';
  const reason = text(record(sealedEvent?.payload).reason);
  const failed =
    FAILED_SEAL_REASONS.includes(reason) ||
    events.some((event) => event.kind === 'ActionFailed');
  return failed ? 'failed' : 'sealed';
}

/** Short header label for one phase. */
export function subagentPhaseLabel(phase: SubagentPhase): string {
  return PHASE_LABEL[phase];
}

/**
 * Stable negative turn id for an open child view. Turn ids key the per-group
 * collapse state, so two different children must not share one.
 */
export function subagentViewId(childId: string): number {
  let hash = 0;
  for (const character of childId) hash = (hash * 31 + character.charCodeAt(0)) | 0;
  return -2 - Math.abs(hash % 1_000_000);
}

/**
 * Header title for an open child: the Task description the parent supplied,
 * else the child's own ScopeOpened title, else the bare scope id.
 */
export function subagentTitle(
  childId: string,
  events: readonly AgentEventView[] | undefined,
  hints: readonly TaskChildHint[] = []
): string {
  const hint = hints.find((entry) => entry.childId === childId);
  if (hint?.title) return hint.title;
  for (const event of events ?? []) {
    if (event.kind !== 'ScopeOpened') continue;
    const title = text(record(event.payload).title).trim();
    if (title) return title;
  }
  return childId;
}
