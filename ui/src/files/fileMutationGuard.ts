/**
 * Tracks paths with an in-flight rename/delete so editors skip external
 * reloads for files the server has already moved or removed.
 */
import { normalizeFilePath } from '../components/fileEditorModel';

const heldPaths = new Map<string, number>();

/** Marks paths as mutating; call the returned release once the request settles. */
export function holdFilePaths(paths: string[]): () => void {
  const keys = paths.map(normalizeFilePath).filter(Boolean);
  for (const key of keys) heldPaths.set(key, (heldPaths.get(key) ?? 0) + 1);
  let released = false;
  return () => {
    if (released) return;
    released = true;
    for (const key of keys) {
      const next = (heldPaths.get(key) ?? 0) - 1;
      if (next <= 0) heldPaths.delete(key);
      else heldPaths.set(key, next);
    }
  };
}

/** True while a rename/delete for this path has not settled. */
export function isFilePathHeld(path: string): boolean {
  return heldPaths.has(normalizeFilePath(path));
}
