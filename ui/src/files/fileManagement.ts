/** Pure path rules shared by the explorer file actions and tests. */

/** Result of validating one user-entered workspace file path. */
export type FilePathCheck =
  | { ok: true; path: string }
  | { ok: false; message: string };

/** Normalizes separators and leading `./` for stable comparison and display. */
export function normalizeManagedPath(raw: string): string {
  return String(raw || '')
    .replace(/\\/g, '/')
    .replace(/^(\.\/)+/, '')
    .replace(/\/+/g, '/')
    .replace(/^\/+/, '');
}

/** Directory part of a normalized workspace path, or empty at the root. */
export function parentDirectory(path: string): string {
  const normalized = normalizeManagedPath(path).replace(/\/$/, '');
  const index = normalized.lastIndexOf('/');
  return index > 0 ? normalized.slice(0, index) : '';
}

/** Last path segment used in dialogs and confirmations. */
export function fileName(path: string): string {
  const normalized = normalizeManagedPath(path).replace(/\/$/, '');
  const parts = normalized.split('/').filter(Boolean);
  return parts[parts.length - 1] || normalized;
}

/** Suggests a sibling path for "New file" based on the open file's directory. */
export function suggestNewFilePath(openFile?: string | null): string {
  const parent = parentDirectory(openFile || '');
  return parent ? `${parent}/new-file.ts` : 'new-file.ts';
}

/** Rejects empty, absolute, trailing-separator and traversal-style inputs. */
export function checkFilePathInput(raw: string): FilePathCheck {
  const trimmed = String(raw || '').trim();
  if (!trimmed) return { ok: false, message: 'File path is required.' };
  if (trimmed.includes('\0')) {
    return { ok: false, message: 'Path contains an invalid character.' };
  }
  const slashed = trimmed.replace(/\\/g, '/');
  if (slashed.endsWith('/')) {
    return { ok: false, message: 'Path must name a file.' };
  }
  const stripped = slashed.replace(/^(\.\/)+/, '');
  if (stripped.startsWith('/') || /^[A-Za-z]:\//.test(stripped)) {
    return { ok: false, message: 'Path must be relative to the workspace.' };
  }
  const parts = stripped.split('/');
  if (parts.some((part) => !part || part === '.' || part === '..')) {
    return { ok: false, message: 'Path cannot contain . or .. segments.' };
  }
  return { ok: true, path: parts.join('/') };
}

/** New-file check: optionally also rejects an existing inventory path. */
export function validateNewFilePath(raw: string, existingPaths: string[]): FilePathCheck {
  const checked = checkFilePathInput(raw);
  if (!checked.ok) return checked;
  const existing = new Set(existingPaths.map(normalizeManagedPath));
  if (existing.has(checked.path)) {
    return { ok: false, message: `A file already exists at ${checked.path}.` };
  }
  return checked;
}

/** Joins a new entry name inside the folder targeted by the explorer inline input. */
export function joinExplorerPath(folder: string, rawName: string): string {
  const dir = normalizeManagedPath(folder).replace(/\/+$/, '');
  const name = normalizeManagedPath(rawName);
  if (!dir) return name;
  return name ? `${dir}/${name}` : dir;
}

/** New-folder check: no collision with existing files or directories. */
export function validateNewDirectoryPath(
  raw: string,
  existingPaths: string[],
  existingDirectories: string[] = []
): FilePathCheck {
  const checked = checkFilePathInput(raw);
  if (!checked.ok) return checked;
  const taken = new Set(
    [...existingPaths, ...existingDirectories].map(normalizeManagedPath).filter(Boolean)
  );
  if (taken.has(checked.path)) {
    return { ok: false, message: `An item already exists at ${checked.path}.` };
  }
  const inside = [...taken].some((entry) => entry.startsWith(`${checked.path}/`));
  if (inside) {
    return { ok: false, message: `A file already exists at ${checked.path}.` };
  }
  return checked;
}

/** Rename check: a different normalized path that does not collide with another file. */
export function validateRenameTarget(
  raw: string,
  fromPath: string,
  existingPaths: string[]
): FilePathCheck {
  const checked = checkFilePathInput(raw);
  if (!checked.ok) return checked;
  const source = normalizeManagedPath(fromPath);
  if (checked.path === source) {
    return { ok: false, message: 'Choose a different name or location.' };
  }
  const existing = new Set(existingPaths.map(normalizeManagedPath));
  existing.delete(source);
  if (existing.has(checked.path)) {
    return { ok: false, message: `A file already exists at ${checked.path}.` };
  }
  return checked;
}

/** Keeps the open editor path in step when its file is renamed elsewhere. */
export function renamedOpenFile(
  openFile: string | null,
  fromPath: string,
  toPath: string
): string | null {
  if (!openFile) return null;
  return normalizeManagedPath(openFile) === normalizeManagedPath(fromPath)
    ? normalizeManagedPath(toPath)
    : openFile;
}

/** True when a removed file is the one currently open in an editor. */
export function shouldCloseOpenFile(openFile: string | null, removedPath: string): boolean {
  return Boolean(openFile) && normalizeManagedPath(openFile || '') === normalizeManagedPath(removedPath);
}
