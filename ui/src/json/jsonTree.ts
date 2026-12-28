/**
 * Pure helpers for the JSON explorer. The component owns only expanded state;
 * every read, write, rename and delete is a pure transform so the node test
 * suite can prove the behaviour without a renderer.
 */

/** A path into a JSON value. Numbers index arrays; strings name object keys. */
export type TreePath = Array<string | number>;

/** The JSON type of one row. */
export type TreeNodeType = 'object' | 'array' | 'string' | 'number' | 'boolean' | 'null';

/** One row the explorer renders. */
export interface TreeRow {
  path: TreePath;
  parent: TreePath;
  label: string;
  depth: number;
  kind: 'branch' | 'leaf';
  type: TreeNodeType;
  value: unknown;
  count?: number;
}

/** Classify one JSON value for the row renderer. */
export function nodeType(value: unknown): TreeNodeType {
  if (value === null) return 'null';
  if (Array.isArray(value)) return 'array';
  if (typeof value === 'object') return 'object';
  if (typeof value === 'string') return 'string';
  if (typeof value === 'number') return 'number';
  if (typeof value === 'boolean') return 'boolean';
  return 'null';
}

/** Read one value by path. A missing path yields undefined. */
export function getAt(root: unknown, path: TreePath): unknown {
  return path.reduce<unknown>(
    (value, key) => (value == null ? undefined : (value as Record<string | number, unknown>)[key]),
    root
  );
}

/**
 * Write one value by path without mutating the original. React state needs a
 * new identity on every edit, so the explorer never writes in place.
 */
export function setAt(root: unknown, path: TreePath, value: unknown): unknown {
  if (path.length === 0) return value;
  const [key, ...rest] = path;
  if (Array.isArray(root)) {
    const next = [...root];
    next[Number(key)] = setAt(next[Number(key)], rest, value);
    return next;
  }
  const next = { ...((root ?? {}) as Record<string, unknown>) };
  next[String(key)] = setAt(next[String(key)], rest, value);
  return next;
}

/** Remove one value by path: splice arrays, omit object keys. */
export function deleteAt(root: unknown, path: TreePath): unknown {
  if (path.length === 0) return root;
  const parentPath = path.slice(0, -1);
  const key = path[path.length - 1];
  const parent = getAt(root, parentPath);
  if (Array.isArray(parent)) {
    const next = [...parent];
    next.splice(Number(key), 1);
    return setAt(root, parentPath, next);
  }
  const next = { ...((parent ?? {}) as Record<string, unknown>) };
  delete next[String(key)];
  return setAt(root, parentPath, next);
}

/** Rename an object key in place in key order. Arrays keep their indices. */
export function renameKeyAt(root: unknown, path: TreePath, newKey: string): unknown {
  if (path.length === 0) return root;
  const parentPath = path.slice(0, -1);
  const oldKey = String(path[path.length - 1]);
  const parent = getAt(root, parentPath);
  if (!parent || Array.isArray(parent)) return root;
  const rebuilt: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(parent as Record<string, unknown>)) {
    rebuilt[key === oldKey ? newKey : key] = value;
  }
  return setAt(root, parentPath, rebuilt);
}

/** A blank array entry: objects get {}, numbers zero, booleans false, text "". */
export function blankArrayItem(items: unknown[]): unknown {
  const first = items[0];
  if (first !== null && typeof first === 'object' && !Array.isArray(first)) return {};
  if (typeof first === 'number') return 0;
  if (typeof first === 'boolean') return false;
  return '';
}

/** The breadcrumb text for one path. */
export function pathText(rootLabel: string, path: TreePath): string {
  return [rootLabel, ...path.map(String)].join(' / ');
}

/** Preorder rows for the explorer. Root stays open; branches start collapsed. */
export function treeRowsFor(root: unknown, rootLabel = 'root'): TreeRow[] {
  const rows: TreeRow[] = [];
  const walk = (value: unknown, path: TreePath, parent: TreePath, depth: number) => {
    const type = nodeType(value);
    const isBranch = type === 'object' || type === 'array';
    rows.push({
      path,
      parent,
      label: path.length ? String(path[path.length - 1]) : rootLabel,
      depth,
      kind: isBranch ? 'branch' : 'leaf',
      type,
      value,
      ...(isBranch
        ? { count: Array.isArray(value) ? value.length : Object.keys(value as object).length }
        : {}),
    });
    if (!isBranch) return;
    const entries = Array.isArray(value)
      ? value.map((item, index) => [index, item] as const)
      : Object.entries(value as Record<string, unknown>);
    for (const [key, child] of entries) walk(child, [...path, key], path, depth + 1);
  };
  walk(root, [], [], 0);
  return rows;
}

/**
 * Turn loose text into the closest JSON scalar: null, boolean, number or text.
 * A quoted or bracketed entry is parsed as JSON so an object can become a
 * branch from a value cell.
 */
export function parseScalarText(text: string): unknown {
  const trimmed = text.trim();
  if (trimmed === '' || trimmed === 'null') return null;
  if (trimmed === 'true') return true;
  if (trimmed === 'false') return false;
  if (/^-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?$/.test(trimmed)) return Number(trimmed);
  if (trimmed.startsWith('"') || trimmed.startsWith('[') || trimmed.startsWith('{')) {
    try {
      return JSON.parse(trimmed);
    } catch {
      return text;
    }
  }
  return text;
}
