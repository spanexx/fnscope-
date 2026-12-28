/** Workspace file inventory, raw read and optimistic-concurrency save routes. */
import { asNumber, asString, isRecord, requestJsonDetailed } from '../api/http';
import type {
  FileContentResponse,
  FileSaveResponse,
  ScopeFileEntry,
  ScopeFilesResponse,
} from '../types/index';

const SCOPES_URL = '/api/scopes';

function fileScopeUrl(scopeId: string): string {
  return `${SCOPES_URL}/${encodeURIComponent(scopeId)}`;
}

function normalizeFileEntry(value: unknown): ScopeFileEntry | null {
  if (!isRecord(value)) return null;
  const path = asString(value.path).trim();
  if (!path) return null;
  return {
    path,
    size: Math.max(0, asNumber(value.size)),
    mtimeMs: Math.max(0, asNumber(value.mtimeMs)),
    language: asString(value.language, 'Other') || 'Other',
  };
}

/** Lists every editable text file under one scope's registered root. */
export async function fetchScopeFiles(
  scopeId: string,
  signal?: AbortSignal
): Promise<ScopeFilesResponse> {
  const url = `${fileScopeUrl(scopeId)}/files`;
  const raw = await requestJsonDetailed(url, { signal });
  if (!isRecord(raw) || raw.ok !== true || !Array.isArray(raw.files)) {
    throw new SyntaxError(`${url} did not return a file list`);
  }
  const files = raw.files
    .map(normalizeFileEntry)
    .filter((entry): entry is ScopeFileEntry => entry !== null);
  return { ok: true, files, truncated: raw.truncated === true };
}

/** Reads raw UTF-8 file content plus its base hash and mtime. */
export async function fetchFileContent(
  scopeId: string,
  path: string,
  signal?: AbortSignal
): Promise<FileContentResponse> {
  const params = new URLSearchParams({ path });
  const url = `${fileScopeUrl(scopeId)}/file/content?${params.toString()}`;
  const raw = await requestJsonDetailed(url, { signal });
  if (!isRecord(raw) || raw.ok !== true || typeof raw.content !== 'string') {
    throw new SyntaxError(`${url} did not return file content`);
  }
  return {
    ok: true,
    path: asString(raw.path, path) || path,
    content: raw.content,
    size: Math.max(0, asNumber(raw.size, raw.content.length)),
    mtimeMs: Math.max(0, asNumber(raw.mtimeMs)),
    hash: asString(raw.hash),
    readOnly: raw.readOnly === true,
  };
}

/** Saves one file with base-hash optimistic concurrency; 409 keeps its body. */
export async function saveFileContent(
  scopeId: string,
  path: string,
  content: string,
  baseHash: string
): Promise<FileSaveResponse> {
  const url = `${fileScopeUrl(scopeId)}/file`;
  const raw = await requestJsonDetailed(url, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ path, content, baseHash }),
  });
  if (!isRecord(raw) || raw.ok !== true) {
    throw new SyntaxError(`${url} did not save the file`);
  }
  return {
    ok: true,
    path: asString(raw.path, path) || path,
    size: Math.max(0, asNumber(raw.size, content.length)),
    mtimeMs: Math.max(0, asNumber(raw.mtimeMs)),
    hash: asString(raw.hash),
  };
}
