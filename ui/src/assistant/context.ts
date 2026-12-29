import type {
  AgentFocus,
  AssistantContextSummary,
  FnGraph,
  FnRecord,
  ScreenSnapshot,
} from '../types/index';
import type { AssistantMention } from './askContext';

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

function baseName(path: string): string {
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] || path;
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
  const deduped = context.deduped?.length ?? 0;
  if (deduped > 0) {
    parts.push(`${deduped} deduped`);
  }
  const omitted = context.omittedInline?.length ?? 0;
  if (context.spilled) {
    parts.push(`${omitted || 1} spilled \u2192 ${baseName(context.spilled.path)}`);
  }
  return `Context sent: ${parts.join(' \u00b7 ')}`;
}

/** True when the summary carries anything the disclosure badge should report. */
export function hasContextDisclosure(context: AssistantContextSummary): boolean {
  return Boolean(
    context.callers > 0 ||
      context.steps > 0 ||
      (context.deduped?.length ?? 0) > 0 ||
      (context.omittedInline?.length ?? 0) > 0 ||
      context.spilled
  );
}

/**
 * Full disclosure for the title attribute: the compact line plus every
 * deduped item, the sections kept out of the inline prompt and the spill file.
 */
export function assistantContextTitle(context: AssistantContextSummary): string {
  const lines = [assistantContextLine(context)];
  if (context.deduped?.length) {
    lines.push(`Deduped: ${context.deduped.join('; ')}`);
  }
  if (context.omittedInline?.length) {
    lines.push(`Omitted inline: ${context.omittedInline.join('; ')}`);
  }
  if (context.spilled) {
    lines.push(
      `Spill file: ${context.spilled.path} (${context.spilled.chars} chars, ${context.spilled.lines} lines)`
    );
  }
  return lines.join('\n');
}

/** True when the screen snapshot already names the same target as the focus. */
export function snapshotNamesFocus(
  snapshot: ScreenSnapshot | null | undefined,
  focus: AgentFocus | null | undefined
): boolean {
  if (!snapshot || !focus) return false;
  if (snapshot.scope.id === focus.id) return true;
  if (snapshot.selection.nodeIds.includes(focus.id)) return true;
  if (focus.kind === 'schema' && snapshot.selection.schemaSelectedIds.includes(focus.id)) {
    return true;
  }
  if (focus.kind === 'draft' && snapshot.selection.draftSelectedIds.includes(focus.id)) {
    return true;
  }
  return false;
}

/**
 * Honest working-focus note for the prompt tail; empty when the snapshot
 * already carries the same target.
 */
export function agentFocusNote(
  focus: AgentFocus | null | undefined,
  snapshot?: ScreenSnapshot | null
): string {
  if (!focus || snapshotNamesFocus(snapshot, focus)) return '';
  return `Current working focus (set by the assistant's app.focus) is ${focus.kind} "${focus.name}" (${focus.id}). Treat it as the subject unless the question says otherwise.`;
}

/** Clears a function focus once the user selects a different function. */
export function focusStaleForSelection(
  focus: AgentFocus | null | undefined,
  selectedFnId: string | null | undefined
): boolean {
  return Boolean(focus && focus.kind === 'function' && selectedFnId && focus.id !== selectedFnId);
}

/** Builds the hidden focus note for the prompt tail (mentions + working focus). */
export function assistantFocusText(
  mentions: readonly AssistantMention[],
  focus: AgentFocus | null | undefined,
  snapshot?: ScreenSnapshot | null
): string {
  const parts: string[] = [];
  if (mentions.length) {
    parts.push(
      `The user explicitly mentioned: ${mentions
        .map((entry) => `${entry.label}${entry.detail ? ` (${entry.detail})` : ''}`)
        .join('; ')}. Treat these as the focus of the question.`
    );
  }
  const note = agentFocusNote(focus, snapshot);
  if (note) parts.push(note);
  return parts.join('\n');
}
