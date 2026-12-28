/**
 * Change Blueprint helpers (schema 23): preview-only until an explicit guarded
 * apply. Patches are targeted span/hunk replacements with base hashes; there is
 * no full-file content field in the preview payload.
 */
import type { ContextRef } from '../types/index';

/** One targeted replacement inside one project file. */
export interface ChangePatch {
  id: string;
  filePath: string;
  baseHash: string;
  startLine?: number;
  endLine?: number;
  oldText: string;
  replacement: string;
  status: string;
  appliedAt?: string;
}

/** One Change Blueprint preview/apply/promotion record. */
export interface ChangeBlueprint {
  id: string;
  title: string;
  summary: string;
  annotationIds: string[];
  status: string;
  patches: ChangePatch[];
  createdBy: string;
  appliedAt?: string;
  promotedAt?: string;
  createdAt?: string;
  updatedAt?: string;
}

/** Preview request payload (baseHash is filled by the server from the file). */
export interface ChangePreviewRequest {
  title: string;
  summary?: string;
  annotationIds?: string[];
  patches: {
    id?: string;
    filePath: string;
    oldText: string;
    replacement: string;
    startLine?: number;
    endLine?: number;
  }[];
}

/** Status counts returned by the change-blueprints route. */
export interface ChangeCounts {
  preview: number;
  applied: number;
  promoted: number;
  rejected: number;
  stale: number;
}

/** List response for change blueprints. */
export interface ChangeListResult {
  changeBlueprints: ChangeBlueprint[];
  counts: ChangeCounts;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function text(value: unknown): string {
  return typeof value === 'string' ? value.trim() : '';
}

function optionalNumber(value: unknown): number | undefined {
  if (typeof value !== 'number' || !Number.isFinite(value) || value <= 0) return undefined;
  return Math.floor(value);
}

/** Validates one targeted patch; empty oldText is rejected (no full-file rewrite). */
export function normalizeChangePatch(value: unknown): ChangePatch | null {
  if (!isRecord(value)) return null;
  const filePath = text(value.filePath);
  const oldText = typeof value.oldText === 'string' ? value.oldText : '';
  const replacement = typeof value.replacement === 'string' ? value.replacement : '';
  if (!filePath || !oldText) return null;
  return {
    id: text(value.id),
    filePath,
    baseHash: text(value.baseHash),
    ...(optionalNumber(value.startLine) ? { startLine: optionalNumber(value.startLine) } : {}),
    ...(optionalNumber(value.endLine) ? { endLine: optionalNumber(value.endLine) } : {}),
    oldText,
    replacement,
    status: text(value.status) || 'preview',
    ...(text(value.appliedAt) ? { appliedAt: text(value.appliedAt) } : {}),
  };
}

/** Validates one Change Blueprint from route JSON. */
export function normalizeChangeBlueprint(value: unknown): ChangeBlueprint | null {
  const raw = isRecord(value) && isRecord(value.changeBlueprint) ? value.changeBlueprint : value;
  if (!isRecord(raw)) return null;
  const id = text(raw.id);
  const title = text(raw.title);
  if (!id || !title) return null;
  const patches = Array.isArray(raw.patches)
    ? raw.patches
        .map(normalizeChangePatch)
        .filter((patch): patch is ChangePatch => Boolean(patch))
    : [];
  return {
    id,
    title,
    summary: text(raw.summary),
    annotationIds: Array.isArray(raw.annotationIds)
      ? raw.annotationIds.map(text).filter(Boolean)
      : [],
    status: text(raw.status) || 'preview',
    patches,
    createdBy: text(raw.createdBy) || 'user',
    ...(text(raw.appliedAt) ? { appliedAt: text(raw.appliedAt) } : {}),
    ...(text(raw.promotedAt) ? { promotedAt: text(raw.promotedAt) } : {}),
    ...(text(raw.createdAt) ? { createdAt: text(raw.createdAt) } : {}),
    ...(text(raw.updatedAt) ? { updatedAt: text(raw.updatedAt) } : {}),
  };
}

/** Validates a `GET /change-blueprints` response. */
export function normalizeChangeList(value: unknown): ChangeListResult {
  const raw = isRecord(value) ? value : {};
  const list = Array.isArray(raw.changeBlueprints) ? raw.changeBlueprints : [];
  const changeBlueprints = list
    .map(normalizeChangeBlueprint)
    .filter((entry): entry is ChangeBlueprint => Boolean(entry));
  const countsRaw = isRecord(raw.counts) ? raw.counts : {};
  const count = (key: string): number => {
    const value = countsRaw[key];
    return typeof value === 'number' && Number.isFinite(value) && value > 0
      ? Math.floor(value)
      : 0;
  };
  return {
    changeBlueprints,
    counts: {
      preview: count('preview'),
      applied: count('applied'),
      promoted: count('promoted'),
      rejected: count('rejected'),
      stale: count('stale'),
    },
  };
}

/** Human status label. */
export function changeStatusLabel(status: string): string {
  switch (status) {
    case 'preview':
      return 'Preview';
    case 'applied':
      return 'Applied';
    case 'promoted':
      return 'Promoted';
    case 'rejected':
      return 'Rejected';
    case 'stale':
      return 'Stale';
    default:
      return status || 'Preview';
  }
}

/** A compact one-item preview has exactly one targeted patch. */
export function isCompactPreview(blueprint: Pick<ChangeBlueprint, 'patches'>): boolean {
  return blueprint.patches.length === 1;
}

/** Short description of one patch for compact previews. */
export function patchPreviewLine(patch: ChangePatch): string {
  const span = patch.startLine
    ? ` lines ${patch.startLine}${patch.endLine ? `-${patch.endLine}` : ''}`
    : '';
  return `${patch.filePath}${span} · base ${patch.baseHash.slice(0, 18)}`;
}

/** Clips one hunk display line without altering the actual patch payload. */
export function clipHunk(textValue: string, limit = 140): string {
  const flat = textValue.replace(/\r?\n/g, '\\n');
  return flat.length <= limit ? flat : `${flat.slice(0, limit - 1)}…`;
}

/** Context ref for an applied/promoted preview's annotations. */
export function changeAnnotationRef(blueprint: ChangeBlueprint): ContextRef | null {
  const first = blueprint.annotationIds[0];
  return first ? { kind: 'annotation', id: first } : null;
}
