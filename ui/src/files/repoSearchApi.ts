/** Scoped workspace text-search API and response normalizer for the search modal. */
import { asNumber, asString, isRecord, requestJsonDetailed } from '../api/http';

export interface RepoSearchMatch {
  path: string;
  line: number;
  text: string;
}

export interface RepoSearchResult {
  matches: RepoSearchMatch[];
  truncated: boolean;
  scannedFiles: number;
}

/** Validates one `/search` response and drops malformed rows. */
export function normalizeRepoSearchResult(raw: unknown): RepoSearchResult {
  if (!isRecord(raw) || raw.ok !== true || !Array.isArray(raw.matches)) {
    throw new SyntaxError('/api/scopes/{id}/search did not return matches');
  }
  const matches: RepoSearchMatch[] = [];
  for (const entry of raw.matches) {
    if (!isRecord(entry)) continue;
    const path = asString(entry.path).trim();
    const text = typeof entry.text === 'string' ? entry.text : '';
    const rawLine = typeof entry.line === 'number' ? entry.line : Number(entry.line);
    const line = Math.max(1, Math.floor(Number.isFinite(rawLine) ? rawLine : 1));
    if (!path || !text) continue;
    matches.push({ path, line, text });
  }
  return {
    matches,
    truncated: raw.truncated === true,
    scannedFiles: Math.max(0, Math.floor(asNumber(raw.scannedFiles))),
  };
}

/** Runs a bounded case-insensitive keyword search across the scope repository. */
export async function searchRepository(
  scopeId: string,
  query: string,
  signal?: AbortSignal
): Promise<RepoSearchResult> {
  const params = new URLSearchParams({ q: query.trim(), limit: '150' });
  const url = `/api/scopes/${encodeURIComponent(scopeId)}/search?${params.toString()}`;
  const raw = await requestJsonDetailed(url, { signal });
  return normalizeRepoSearchResult(raw);
}
