/** Survives explorer unmounts so folder expansion and scroll state do not jump. */
export interface ExplorerTreeState {
  folders: string[];
  files: string[];
  scrollTop: number;
  /** False until the first real expansion state has been stored for the scope. */
  initialized: boolean;
}

const cache = new Map<string, ExplorerTreeState>();

function keyFor(scopeId: string): string {
  return scopeId || 'default';
}

/** Reads the cached expansion/scroll state for one scope. */
export function readExplorerTreeState(scopeId: string): ExplorerTreeState {
  const state = cache.get(keyFor(scopeId));
  return state
    ? {
        folders: [...state.folders],
        files: [...state.files],
        scrollTop: state.scrollTop,
        initialized: state.initialized,
      }
    : { folders: [], files: [], scrollTop: 0, initialized: false };
}

/** Saves expanded folders/files while preserving the last scroll position. */
export function writeExplorerExpansion(
  scopeId: string,
  folders: Iterable<string>,
  files: Iterable<string>
): void {
  const key = keyFor(scopeId);
  const previous = cache.get(key);
  cache.set(key, {
    folders: [...folders],
    files: [...files],
    scrollTop: previous?.scrollTop ?? 0,
    initialized: true,
  });
}

/** Saves the explorer scroll offset for one scope. */
export function writeExplorerScroll(scopeId: string, scrollTop: number): void {
  const key = keyFor(scopeId);
  const previous = cache.get(key) ?? {
    folders: [],
    files: [],
    scrollTop: 0,
    initialized: false,
  };
  cache.set(key, {
    folders: previous.folders,
    files: previous.files,
    scrollTop: Math.max(0, Math.round(scrollTop)),
    initialized: previous.initialized,
  });
}
