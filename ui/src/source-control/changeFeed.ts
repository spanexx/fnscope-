/**
 * Pure change-feed helpers: turn the live `GraphChanged` event and the durable
 * ledger rows into one per-function mark map the canvas can render.
 */
import type {
  GraphChanged,
  GraphChangesResponse,
  GraphFunctionChangeView,
} from '../types/index';

/**
 * Parse one SSE `graph` frame. The event is advisory: a malformed payload is
 * dropped, never thrown inside an EventSource listener.
 */
export function parseGraphChanged(data: string): GraphChanged | null {
  let raw: unknown;
  try {
    raw = JSON.parse(data);
  } catch {
    return null;
  }
  if (typeof raw !== 'object' || raw === null || Array.isArray(raw)) return null;
  const record = raw as Record<string, unknown>;
  const list = (value: unknown): string[] =>
    Array.isArray(value) ? value.filter((entry): entry is string => typeof entry === 'string') : [];
  return {
    revision:
      typeof record.revision === 'number' && Number.isFinite(record.revision) ? record.revision : 0,
    source: typeof record.source === 'string' && record.source ? record.source : 'watcher',
    changedPaths: list(record.changedPaths ?? record.changed_paths),
    addedFnIds: list(record.addedFnIds ?? record.added_fn_ids),
    modifiedFnIds: list(record.modifiedFnIds ?? record.modified_fn_ids),
    removedFnIds: list(record.removedFnIds ?? record.removed_fn_ids),
    movedFnIds: list(record.movedFnIds ?? record.moved_fn_ids),
    formattedFnIds: list(record.formattedFnIds ?? record.formatted_fn_ids),
  };
}

/**
 * Ledger rows keyed by function id. A row has no source of its own, so the
 * owning event's source is attached when the response still carries it.
 */
export function marksFromChanges(response: GraphChangesResponse): Map<string, ChangeMark> {
  const sourceByEvent = new Map<string, string>();
  for (const event of response.events) sourceByEvent.set(event.id, event.source);
  const marks = new Map<string, ChangeMark>();
  for (const row of response.changes) {
    const mark = changeMarkFromRow(row);
    const source = sourceByEvent.get(row.eventId);
    const next = source ? { ...mark, source } : mark;
    // The route may return newest-first; an older row must never win the badge.
    const previous = marks.get(row.functionId);
    if (!previous || next.revision >= previous.revision) marks.set(row.functionId, next);
  }
  return marks;
}

/** The five ledger kinds the server classifies a function change into. */
export type ChangeKind = 'added' | 'modified' | 'removed' | 'moved' | 'formatted';

/** What one function's badge, pulse and diff popover need to know. */
export interface ChangeMark {
  kind: ChangeKind;
  source: string;
  revision: number;
  addedLines: number;
  removedLines: number;
  diffText?: string;
  changedStepIds: string[];
  createdAt: string;
  justUpdated: boolean;
}

/** Per-file totals for the scope overview; every kind is always present. */
type FileChangeCounts = {
  added: number;
  modified: number;
  removed: number;
  moved: number;
  formatted: number;
};

/** An unknown ledger kind degrades to `modified`, never to a missing badge. */
function changeKindOf(value: string): ChangeKind {
  return value === 'added' || value === 'removed' || value === 'moved' || value === 'formatted'
    ? value
    : 'modified';
}

function emptyCounts(): FileChangeCounts {
  return { added: 0, modified: 0, removed: 0, moved: 0, formatted: 0 };
}

/**
 * One broadcast becomes one mark per function id. Line counts and step ids are
 * unknown here (the event carries only ids), so the ledger refill fills them.
 */
export function changeMarksFromEvent(event: GraphChanged): Map<string, ChangeMark> {
  const marks = new Map<string, ChangeMark>();
  const createdAt = new Date().toISOString();
  const record = (ids: string[], kind: ChangeKind) => {
    for (const id of ids) {
      if (!id) continue;
      marks.set(id, {
        kind,
        source: event.source,
        revision: event.revision,
        addedLines: 0,
        removedLines: 0,
        changedStepIds: [],
        createdAt,
        justUpdated: false,
      });
    }
  };
  record(event.addedFnIds, 'added');
  record(event.modifiedFnIds, 'modified');
  record(event.removedFnIds, 'removed');
  record(event.movedFnIds, 'moved');
  record(event.formattedFnIds, 'formatted');
  return marks;
}

/** One ledger row as a mark; the row has no source, so a later merge keeps the event's. */
export function changeMarkFromRow(row: GraphFunctionChangeView): ChangeMark {
  return {
    kind: changeKindOf(row.changeKind),
    source: '',
    revision: row.revision,
    addedLines: Math.max(0, row.addedLines),
    removedLines: Math.max(0, row.removedLines),
    ...(row.diffText ? { diffText: row.diffText } : {}),
    changedStepIds: [...row.changedStepIds],
    createdAt: row.createdAt,
    justUpdated: false,
  };
}

/**
 * Incoming marks win field by field, but an existing pulse and the event's
 * source survive a ledger refill that knows neither.
 */
export function mergeChangeMarks(
  current: Map<string, ChangeMark>,
  incoming: Map<string, ChangeMark>,
  justUpdated: boolean
): Map<string, ChangeMark> {
  const next = new Map(current);
  for (const [functionId, mark] of incoming) {
    const previous = current.get(functionId);
    next.set(functionId, {
      ...mark,
      source: mark.source || previous?.source || '',
      justUpdated: justUpdated ? true : (previous?.justUpdated ?? mark.justUpdated),
    });
  }
  return next;
}

/** Ends the 3 s pulse without touching the calm badge; same map when nothing pulsed. */
export function clearJustUpdated(marks: Map<string, ChangeMark>): Map<string, ChangeMark> {
  let changed = false;
  const next = new Map<string, ChangeMark>();
  for (const [functionId, mark] of marks) {
    if (mark.justUpdated) {
      next.set(functionId, { ...mark, justUpdated: false });
      changed = true;
    } else {
      next.set(functionId, mark);
    }
  }
  return changed ? next : marks;
}

/** Compact badge text; a modified mark never shows a zero side of its line delta. */
export function changeBadgeLabel(mark: ChangeMark): string {
  switch (mark.kind) {
    case 'added':
      return 'New';
    case 'removed':
      return 'Removed';
    case 'moved':
      return 'Moved';
    case 'formatted':
      return 'Formatted';
    case 'modified':
    default: {
      const parts: string[] = [];
      if (mark.addedLines > 0) parts.push(`+${mark.addedLines}`);
      if (mark.removedLines > 0) parts.push(`-${mark.removedLines}`);
      return parts.length ? `Updated ${parts.join('/')}` : 'Updated';
    }
  }
}

/** Badge colour family: additions are good, edits and moves need attention. */
export function changeBadgeTone(mark: ChangeMark): 'ok' | 'accent' | 'warn' | 'neutral' {
  switch (mark.kind) {
    case 'added':
      return 'ok';
    case 'modified':
    case 'moved':
      return 'accent';
    case 'formatted':
    case 'removed':
    default:
      return 'neutral';
  }
}

/** Readable name for a rescan source; unknown sources pass through untouched. */
export function changeSourceLabel(source: string): string {
  switch (source) {
    case 'agent':
      return 'Agent';
    case 'tool':
      return 'Tool';
    case 'shell':
      return 'Shell';
    case 'watcher':
      return 'File watcher';
    case 'manual':
      return 'Manual';
    default:
      return source;
  }
}

/** Count marks per file; a function the graph no longer knows lands under `unknown`. */
export function fileChangeRollup(
  marks: Map<string, ChangeMark>,
  fileByFunction: Map<string, string>
): Map<string, FileChangeCounts> {
  const rollup = new Map<string, FileChangeCounts>();
  for (const [functionId, mark] of marks) {
    const file = fileByFunction.get(functionId) || 'unknown';
    const counts = rollup.get(file) ?? emptyCounts();
    counts[mark.kind] += 1;
    rollup.set(file, counts);
  }
  return rollup;
}
