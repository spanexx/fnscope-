import { isRecord, requestJsonDetailed } from '../api/http';

/** Result of opening a folder or file path in the local workspace. */
export interface OpenWorkspaceResult {
  scopeId: string | null;
  /** Relative path inside the scanned folder when the opened path was a file. */
  file: string | null;
  /** Canonical folder that was scanned, for terminal cwd hand-off. */
  folderPath: string | null;
}

/** Scans a local folder (or a file's folder) and returns scope plus file target. */
export async function openWorkspaceDetailed(
  path: string,
  signal?: AbortSignal
): Promise<OpenWorkspaceResult> {
  const raw = await requestJsonDetailed('/api/workspace/open', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ path }),
    signal,
  });
  if (!isRecord(raw) || raw.ok !== true) {
    throw new SyntaxError('/api/workspace/open did not return a scan result');
  }
  return {
    scopeId: typeof raw.scopeId === 'string' ? raw.scopeId : null,
    file: typeof raw.file === 'string' && raw.file.trim() ? raw.file.trim() : null,
    folderPath:
      typeof raw.folderPath === 'string' && raw.folderPath.trim() ? raw.folderPath : null,
  };
}

/** Scans a local folder (or a file's folder) and returns the registered scope id. */
export async function openWorkspace(path: string, signal?: AbortSignal): Promise<string | null> {
  return (await openWorkspaceDetailed(path, signal)).scopeId;
}
