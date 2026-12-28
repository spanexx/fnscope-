/**
 * Pure composer context-target rules: mention scanning, candidate filtering,
 * de-duplication, and visible labels. Kept DOM-free for unit tests.
 */
import type { ContextCandidate, ContextRef, ContextTargetKind } from '../types/index';

/** Maximum explicit context targets sent with one prompt. */
export const CONTEXT_REF_LIMIT = 4;

/** Stable identity for de-duplicating an explicit context target. */
export function contextRefKey(ref: ContextRef): string {
  return `${ref.kind}:${ref.id}`;
}

/** Appends one target without duplicates or exceeding the explicit limit. */
export function mergeContextRefs(existing: ContextRef[], next: ContextRef): ContextRef[] {
  const key = contextRefKey(next);
  if (existing.some((entry) => contextRefKey(entry) === key)) return existing;
  if (existing.length >= CONTEXT_REF_LIMIT) return existing;
  return [...existing, next];
}

/** Removes one target by its stable key. */
export function removeContextRef(existing: ContextRef[], key: string): ContextRef[] {
  return existing.filter((entry) => contextRefKey(entry) !== key);
}

/** Human label for a view target id. */
export function viewContextLabel(view: string): string {
  switch (view) {
    case 'story':
      return 'Story view';
    case 'map':
      return '1-Hop view';
    case 'split':
      return 'Split view';
    case 'raw':
      return 'Raw view';
    case 'node':
      return 'Node view';
    default:
      return `${view} view`;
  }
}

/** Slash-command slug for a skill name or id (`teach` -> `teach`). */
export function skillCommandSlug(value: string): string {
  const slug = value
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '');
  return slug || 'skill';
}

/** Slash command displayed for a project skill; builtin keeps `/builtin-default`. */
export function skillCommandName(label: string, id: string): string {
  if (id === 'builtin-default') return 'builtin-default';
  return skillCommandSlug(label);
}

/** Human label for a context target kind. */
export function contextKindLabel(kind: ContextTargetKind): string {
  switch (kind) {
    case 'project':
      return 'Project';
    case 'view':
      return 'View';
    case 'schema':
      return 'Schema';
    case 'annotation':
      return 'Annotation';
    case 'draft':
      return 'Draft';
    case 'type':
      return 'Type / Model';
    case 'function':
      return 'Function';
    case 'file':
      return 'File';
    case 'goal':
      return 'Goal';
    case 'skill':
      return 'Skill';
    default:
      return kind;
  }
}

/** Finds an active `@` mention token ending at the caret, if any. */
export function mentionTriggerAt(
  value: string,
  caret: number
): { start: number; end: number; query: string } | null {
  const position = Math.max(0, Math.min(value.length, caret));
  const before = value.slice(0, position);
  const at = before.lastIndexOf('@');
  if (at < 0) return null;
  if (at > 0 && !/\s/.test(before[at - 1] ?? '')) return null;
  const query = before.slice(at + 1);
  if (/\s/.test(query)) return null;
  return { start: at, end: position, query };
}

/** Finds a leading `/` command token, if any. */
export function slashTriggerAt(
  value: string,
  caret: number
): { start: number; end: number; query: string } | null {
  const position = Math.max(0, Math.min(value.length, caret));
  const before = value.slice(0, position);
  const match = /^\/([a-z-]*)$/i.exec(before);
  if (!match) return null;
  return { start: 0, end: position, query: match[1] ?? '' };
}

/** Filters context candidates by name, id, detail and kind; empty query keeps order. */
export function filterContextCandidates(
  candidates: ContextCandidate[],
  query: string
): ContextCandidate[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return candidates;
  const terms = needle.split(/\s+/).filter(Boolean);
  return candidates.filter((candidate) => {
    const haystack = `${candidate.label} ${candidate.id} ${candidate.kind} ${candidate.detail}`.toLowerCase();
    return terms.every((term) => haystack.includes(term));
  });
}

/** Replaces a trigger token with `@label ` and returns the next text and caret. */
export function insertMentionText(
  value: string,
  start: number,
  end: number,
  label: string
): { value: string; caret: number } {
  const token = `@${label} `;
  const next = `${value.slice(0, start)}${token}${value.slice(end)}`;
  return { value: next, caret: start + token.length };
}

/** Removes a slash command token and returns the next text and caret. */
export function stripSlashCommand(
  value: string,
  start: number,
  end: number
): { value: string; caret: number } {
  const next = `${value.slice(0, start)}${value.slice(end)}`;
  return { value: next, caret: start };
}

/** Character counter appears only once a prompt approaches the safe ceiling. */
export const QUESTION_CHAR_LIMIT = 50_000;
export const QUESTION_CHAR_COUNTER_THRESHOLD = 40_000;

/** Optional character counter text; null while far below the ceiling. */
export function questionCounterLabel(length: number): string | null {
  if (length < QUESTION_CHAR_COUNTER_THRESHOLD) return null;
  return `${length.toLocaleString('en-US')} / ${QUESTION_CHAR_LIMIT.toLocaleString('en-US')}`;
}
