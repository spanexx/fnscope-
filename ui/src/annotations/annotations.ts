/**
 * Pure annotation helpers (schema 22). Annotations start as user intent;
 * agents may reply with planned proposals, create their own open notes and
 * move only their own notes between `open` and `in_progress`. They can never
 * resolve, dismiss or edit annotations.
 */
import type { AnnotationAnchor, ContextRef } from '../types/index';

/** One annotation attached to a schema, draft, function, type or project. */
export interface Annotation {
  id: string;
  targetKind: string;
  targetId: string;
  targetName?: string;
  title: string;
  body: string;
  status: string;
  author: string;
  /** Explicit author kind (`user` or `agent`); mirrors `author` for new rows. */
  authorKind?: string;
  /** Optional sub-target (`afterStep`, `field`, `lineRange`). */
  anchor?: AnnotationAnchor;
  changeId?: string;
  resolvedBy?: string;
  createdAt?: string;
  updatedAt?: string;
}

/** One reply/proposal on an annotation. */
export interface AnnotationReply {
  id: string;
  annotationId?: string;
  author: string;
  body: string;
  status: string;
  changeId?: string;
  createdAt?: string;
}

/** Status counts returned by the annotations list route. */
export interface AnnotationCounts {
  open: number;
  stale: number;
  inProgress: number;
  resolved: number;
  dismissed: number;
  active: number;
}

/** One annotations list response. */
export interface AnnotationListResult {
  annotations: Annotation[];
  counts: AnnotationCounts;
}

export const ANNOTATION_STATUSES = ['open', 'stale', 'in_progress', 'resolved', 'dismissed'] as const;
export const ANNOTATION_TARGET_KINDS = ['schema', 'draft', 'function', 'type'] as const;
/** Maximum annotations shown in one `@annotation` context block. */
export const ANNOTATION_CONTEXT_LIMIT = 25;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function text(value: unknown): string {
  return typeof value === 'string' ? value.trim() : '';
}

/** Validates an optional sub-anchor; junk fields are dropped, never guessed. */
export function normalizeAnnotationAnchor(value: unknown): AnnotationAnchor | undefined {
  if (!isRecord(value)) return undefined;
  const afterStep = text(value.afterStep);
  const field = text(value.field);
  let lineRange: { start: number; end: number } | undefined;
  if (isRecord(value.lineRange)) {
    const start = Number(value.lineRange.start);
    const end = Number(value.lineRange.end);
    if (
      Number.isFinite(start) &&
      Number.isFinite(end) &&
      start >= 1 &&
      end >= start
    ) {
      lineRange = { start: Math.floor(start), end: Math.floor(end) };
    }
  }
  const anchor: AnnotationAnchor = {
    ...(afterStep ? { afterStep } : {}),
    ...(field ? { field } : {}),
    ...(lineRange ? { lineRange } : {}),
  };
  return afterStep || field || lineRange ? anchor : undefined;
}

/** Validates one annotation from route or JSON input. */
export function normalizeAnnotation(value: unknown): Annotation | null {
  const raw = isRecord(value) && isRecord(value.annotation) ? value.annotation : value;
  if (!isRecord(raw)) return null;
  const id = text(raw.id);
  const title = text(raw.title);
  if (!id || !title) return null;
  const author = text(raw.author) || 'user';
  const authorKind = text(raw.authorKind) || author;
  const anchor = normalizeAnnotationAnchor(raw.anchor);
  return {
    id,
    targetKind: text(raw.targetKind) || 'schema',
    targetId: text(raw.targetId),
    ...(text(raw.targetName) ? { targetName: text(raw.targetName) } : {}),
    title,
    body: text(raw.body),
    status: text(raw.status) || 'open',
    author,
    authorKind,
    ...(anchor ? { anchor } : {}),
    ...(text(raw.changeId) ? { changeId: text(raw.changeId) } : {}),
    ...(text(raw.resolvedBy) ? { resolvedBy: text(raw.resolvedBy) } : {}),
    ...(text(raw.createdAt) ? { createdAt: text(raw.createdAt) } : {}),
    ...(text(raw.updatedAt) ? { updatedAt: text(raw.updatedAt) } : {}),
  };
}

/** Validates one annotation reply/proposal. */
export function normalizeAnnotationReply(value: unknown): AnnotationReply | null {
  const raw = isRecord(value) && isRecord(value.reply) ? value.reply : value;
  if (!isRecord(raw)) return null;
  const id = text(raw.id);
  const body = text(raw.body);
  if (!id || !body) return null;
  return {
    id,
    ...(text(raw.annotationId) ? { annotationId: text(raw.annotationId) } : {}),
    author: text(raw.author) || 'agent',
    body,
    status: text(raw.status) || 'note',
    ...(text(raw.changeId) ? { changeId: text(raw.changeId) } : {}),
    ...(text(raw.createdAt) ? { createdAt: text(raw.createdAt) } : {}),
  };
}

/** Validates status counts; missing numbers default to 0. */
export function normalizeAnnotationCounts(value: unknown): AnnotationCounts {
  const raw = isRecord(value) ? value : {};
  const count = (key: string): number => {
    const n = raw[key];
    return typeof n === 'number' && Number.isFinite(n) && n > 0 ? Math.floor(n) : 0;
  };
  const open = count('open');
  const stale = count('stale');
  const inProgress = count('inProgress');
  return {
    open,
    stale,
    inProgress,
    resolved: count('resolved'),
    dismissed: count('dismissed'),
    active:
      typeof raw.active === 'number' && Number.isFinite(raw.active)
        ? Math.max(0, Math.floor(raw.active))
        : open + stale + inProgress,
  };
}

/** Validates a `GET /annotations` response. */
export function normalizeAnnotationList(value: unknown): AnnotationListResult {
  const raw = isRecord(value) ? value : {};
  const list = Array.isArray(raw.annotations) ? raw.annotations : [];
  const annotations = list
    .map(normalizeAnnotation)
    .filter((entry): entry is Annotation => Boolean(entry));
  return { annotations, counts: normalizeAnnotationCounts(raw.counts) };
}

/** True when the annotation is still active (`open`, `stale` or in progress). */
export function isActiveAnnotation(annotation: Pick<Annotation, 'status'>): boolean {
  return (
    annotation.status === 'open' ||
    annotation.status === 'stale' ||
    annotation.status === 'in_progress'
  );
}

/** True when the assistant authored this annotation note. */
export function isAgentAnnotation(
  annotation: Pick<Annotation, 'author'> & { authorKind?: string }
): boolean {
  const kind = annotation.authorKind?.trim().toLowerCase() || annotation.author.trim().toLowerCase();
  return kind === 'agent';
}

/** Badge text that distinguishes assistant-authored notes from human intent. */
export function annotationAuthorLabel(author: string): string {
  return author.trim().toLowerCase() === 'agent' ? 'Agent note' : 'User note';
}

/** Human label for annotation status. */
export function annotationStatusLabel(status: string): string {
  switch (status) {
    case 'open':
      return 'Open';
    case 'stale':
      return 'Stale';
    case 'in_progress':
      return 'In progress';
    case 'resolved':
      return 'Resolved';
    case 'dismissed':
      return 'Dismissed';
    default:
      return status || 'Open';
  }
}

/** Exact all-open count sentence shared by UI and context tests. */
export function annotationCountsLine(
  shown: number,
  counts: { open: number; stale: number; inProgress?: number }
): string {
  const inProgress = counts.inProgress ?? 0;
  const total = counts.open + counts.stale + inProgress;
  return `showing ${shown} of ${total} open, ${counts.stale} stale${
    inProgress > 0 ? `, ${inProgress} in progress` : ''
  }`;
}

/** Target reference summary like `schema:sch_123`. */
export function annotationTargetLabel(annotation: Pick<Annotation, 'targetKind' | 'targetId' | 'targetName'>): string {
  const name = annotation.targetName ? ` "${annotation.targetName}"` : '';
  return `${annotation.targetKind}${name} (${annotation.targetId || 'unspecified'})`;
}

/** Context ref used by the "Send to assistant" button for one annotation. */
export function annotationContextRef(annotation: Pick<Annotation, 'id'> | null): ContextRef {
  return annotation ? { kind: 'annotation', id: annotation.id } : { kind: 'annotation', id: 'all' };
}

/** Prompt inserted (never auto-sent) by "Send to assistant" for one annotation. */
export function annotationReviewPrompt(annotation: Annotation): string {
  return [
    'Review this annotation and reply with a planned proposal only; do not edit files directly.',
    `Annotation: ${annotation.title}`,
    `Target: ${annotationTargetLabel(annotation)}`,
    annotation.body ? `Details: ${annotation.body}` : '',
  ]
    .filter(Boolean)
    .join('\n');
}

/** Prompt inserted (never auto-sent) by "Send all open to assistant". */
export function allAnnotationsReviewPrompt(
  counts: Pick<AnnotationCounts, 'open' | 'stale' | 'inProgress'>
): string {
  return `Review the open annotations (${counts.open} open, ${counts.stale} stale, ${counts.inProgress ?? 0} in progress) and tell me which to handle first with planned proposals only; do not edit files directly.`;
}

/** Relative filter for the annotations list route. */
export function annotationStatusFilter(filter: 'active' | 'resolved' | 'dismissed' | 'all'): string {
  if (filter === 'active') return 'active';
  if (filter === 'all') return 'all';
  return filter;
}
