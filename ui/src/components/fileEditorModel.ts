/** Pure parsing helpers for the file editor conflict and error states. */
import { ApiError } from '../api/http';
import { isRecord } from '../api/http';

/** Current disk hash/mtime carried by a conflict banner. */
export interface FileConflict {
  currentHash: string;
  currentMtimeMs: number;
}

/** Normalizes a relative path for GraphChanged path matching. */
export function normalizeFilePath(value: string): string {
  return String(value || '').replace(/\\/g, '/').replace(/^\.?\//, '').replace(/\/+/g, '/');
}

/** True for Markdown files that get the inline rendered preview toggle. */
export function isMarkdownPath(value: string): boolean {
  const normalized = normalizeFilePath(value).toLowerCase();
  return normalized.endsWith('.md') || normalized.endsWith('.markdown');
}

/** Human-readable API or runtime error text. */
export function errorText(error: unknown): string {
  if (error instanceof ApiError) return error.message;
  if (error instanceof Error) return error.message;
  return String(error);
}

/** Extracts a 409 conflict payload, or null for any other failure. */
export function conflictFromError(error: unknown): FileConflict | null {
  if (!(error instanceof ApiError) || error.status !== 409) return null;
  const body = isRecord(error.body) ? error.body : {};
  return {
    currentHash: typeof body.currentHash === 'string' ? body.currentHash : '',
    currentMtimeMs: typeof body.currentMtimeMs === 'number' ? body.currentMtimeMs : 0,
  };
}
