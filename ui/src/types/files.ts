/** Wire shapes for the workspace file inventory and file editor routes. */

/** One editable text file returned by `GET /api/scopes/{id}/files`. */
export interface ScopeFileEntry {
  /** Project-relative path with forward slashes. */
  path: string;
  /** Byte length on disk. */
  size: number;
  /** Modification time in epoch milliseconds. */
  mtimeMs: number;
  /** Display language label inferred from the path. */
  language: string;
}

/** Bounded file inventory response. */
export interface ScopeFilesResponse {
  ok: boolean;
  files: ScopeFileEntry[];
  /** All workspace directories, including empty folders, forward-slash paths. */
  directories: string[];
  truncated: boolean;
}

/** Raw file contents and the hash used for optimistic concurrency. */
export interface FileContentResponse {
  ok: boolean;
  path: string;
  content: string;
  size: number;
  mtimeMs: number;
  hash: string;
  readOnly: boolean;
}

/** Result of one compare-and-swap save. */
export interface FileSaveResponse {
  ok: boolean;
  path: string;
  size: number;
  mtimeMs: number;
  hash: string;
}

/** Result of renaming or moving one file inside the scope. */
export interface FileRenameResponse {
  ok: boolean;
  path: string;
  previousPath: string;
  size: number;
  mtimeMs: number;
}
