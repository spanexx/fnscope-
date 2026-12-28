import type { AssistantContextSummary, FnGraph, FnRecord } from '../types/index';

/** A direct caller or callee allowed to join one assistant turn. */
export interface AssistantNeighbour {
  id: string;
  name: string;
  kind: 'caller' | 'callee';
}

/**
 * Builds the bounded neighbour list the panel may offer. Only resolved callers
 * and callees that exist in this scope qualify; unrelated functions never do.
 */
export function assistantNeighbours(graph: FnGraph, fn: FnRecord): AssistantNeighbour[] {
  const seen = new Set<string>();
  const neighbours: AssistantNeighbour[] = [];
  for (const caller of fn.calledBy) {
    if (!caller.fnId || seen.has(caller.fnId)) continue;
    seen.add(caller.fnId);
    neighbours.push({ id: caller.fnId, name: caller.name, kind: 'caller' });
  }
  for (const step of fn.steps) {
    if (!step.callsFnId || seen.has(step.callsFnId)) continue;
    const callee = graph.functions.find((candidate) => candidate.id === step.callsFnId);
    if (!callee) continue;
    seen.add(callee.id);
    neighbours.push({ id: callee.id, name: callee.name, kind: 'callee' });
  }
  return neighbours;
}

/** Compact drawer header badge; the full breakdown stays in its title. */
export function assistantContextBadge(
  context: Pick<AssistantContextSummary, 'callers' | 'steps'>
): string {
  const callers = `${context.callers} caller${context.callers === 1 ? '' : 's'}`;
  const steps = `${context.steps} step${context.steps === 1 ? '' : 's'}`;
  return `${callers} \u00b7 ${steps}`;
}

/** Discloses the exact context the server reported sending with one answer. */
export function assistantContextLine(context: AssistantContextSummary): string {
  const parts = [
    context.sourceTruncated ? 'selected source (trimmed)' : 'selected source',
    `${context.callers} caller${context.callers === 1 ? '' : 's'}`,
    `${context.callees} callee${context.callees === 1 ? '' : 's'}`,
    `${context.steps} step${context.steps === 1 ? '' : 's'}`,
  ];
  if (context.included > 0) {
    parts.push(`${context.included} neighbour source${context.included === 1 ? '' : 's'}`);
  }
  return `Context sent: ${parts.join(' \u00b7 ')}`;
}
