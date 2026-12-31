/**
 * Defensive payload readers for the append-only agent event stream. Shared by
 * the scope projection so unknown or partial frames never break the timeline.
 */
import type { AgentEventView } from '../types/index';
import type { ScopeFileChange, ScopeShellRun } from './agentEvents';

/** Reads a string field, or an empty string for anything else. */
export function eventText(value: unknown): string {
  return typeof value === 'string' ? value : '';
}

/** Narrows a payload to a string-keyed record, or an empty record. */
export function eventRecord(value: unknown): Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
}

/** Parses the event timestamp into epoch milliseconds, when valid. */
export function eventStartedAt(event: AgentEventView): number | undefined {
  const parsed = Date.parse(event.createdAt);
  return Number.isFinite(parsed) ? parsed : undefined;
}

/** Parses one file change from a JSON record; shared by list and single shapes. */
function parseFileChange(value: Record<string, unknown>): ScopeFileChange | undefined {
  const path = eventText(value.path);
  const diff = eventText(value.diff);
  const added = Number(value.linesAdded ?? 0);
  const removed = Number(value.linesRemoved ?? 0);
  const created = value.created === true || value.isNew === true;
  // Unchanged/blocked entries have no diff and no counters; never show them.
  if (!path || (!diff && added === 0 && removed === 0 && !created)) {
    return undefined;
  }
  return {
    path,
    added: Number.isFinite(added) ? added : 0,
    removed: Number.isFinite(removed) ? removed : 0,
    diff,
    ...(created ? { created: true } : {}),
  };
}

/** Parses every file diff out of an observation output object. */
export function parseFileChanges(output: string): ScopeFileChange[] | undefined {
  if (!output) return undefined;
  try {
    const value = JSON.parse(output) as Record<string, unknown>;
    if (Array.isArray(value.changes)) {
      const changes = value.changes
        .map((entry) => parseFileChange(eventRecord(entry)))
        .filter((entry): entry is ScopeFileChange => Boolean(entry));
      if (changes.length) return changes;
    }
    const single = parseFileChange(value);
    return single ? [single] : undefined;
  } catch {
    // Not a JSON object; no diff pill.
  }
  return undefined;
}

/** Parses a shell run payload out of an observation output object. */
export function parseShellRun(output: string): ScopeShellRun | undefined {
  if (!output) return undefined;
  try {
    const value = JSON.parse(output) as Record<string, unknown>;
    const id = eventText(value.shellId);
    const command = eventText(value.command);
    // A shell payload always names its session or the command it ran; anything
    // else stays a generic output drawer instead of an empty terminal block.
    if (!id && !command) return undefined;
    const rawExit = value.exitCode;
    const exitCode =
      typeof rawExit === 'number' && Number.isFinite(rawExit) ? Math.trunc(rawExit) : null;
    return { id, command, output: eventText(value.output), exitCode };
  } catch {
    // Not a JSON object; no shell block.
  }
  return undefined;
}
