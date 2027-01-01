/** Recursive parent-child file tree for the IDE-style workspace explorer. */
import { formatCount } from '../lib/format';
import type { FnRecord, ScopeFileEntry } from '../types/index';
import { normalizePath } from './grouping';

export interface ExplorerFileNode {
  kind: 'file';
  name: string;
  path: string;
  functions: FnRecord[];
}

export interface ExplorerFolderNode {
  kind: 'folder';
  name: string;
  path: string;
  children: ExplorerTreeNode[];
}

export type ExplorerTreeNode = ExplorerFolderNode | ExplorerFileNode;

interface MutableFolder extends ExplorerFolderNode {
  dirs: Map<string, MutableFolder>;
  fileMap: Map<string, ExplorerFileNode>;
}

function makeFolder(name: string, path: string): MutableFolder {
  return { kind: 'folder', name, path, children: [], dirs: new Map(), fileMap: new Map() };
}

function ensureFolder(root: MutableFolder, folderPath: string): MutableFolder {
  const clean = normalizePath(folderPath);
  if (!clean) return root;
  let current = root;
  let built = '';
  for (const part of clean.split('/').filter(Boolean)) {
    built = built ? `${built}/${part}` : part;
    let next = current.dirs.get(part);
    if (!next) {
      next = makeFolder(part, built);
      current.dirs.set(part, next);
    }
    current = next;
  }
  return current;
}

function ensureFile(root: MutableFolder, filePath: string): ExplorerFileNode {
  const clean = normalizePath(filePath);
  const parts = clean.split('/').filter(Boolean);
  const name = parts.pop() || clean;
  const parent = ensureFolder(root, parts.join('/'));
  let file = parent.fileMap.get(name);
  if (!file) {
    file = { kind: 'file', name, path: clean, functions: [] };
    parent.fileMap.set(name, file);
  }
  return file;
}

function finalizeFolder(folder: MutableFolder): ExplorerFolderNode {
  const folders = [...folder.dirs.values()].sort((a, b) => a.name.localeCompare(b.name));
  const files = [...folder.fileMap.values()].sort((a, b) => a.name.localeCompare(b.name));
  return {
    kind: 'folder',
    name: folder.name,
    path: folder.path,
    children: [
      ...folders.map(finalizeFolder),
      ...files.map((file) => ({
        ...file,
        functions: [...file.functions].sort(
          (a, b) => (a.line || 0) - (b.line || 0) || String(a.name).localeCompare(String(b.name))
        ),
      })),
    ],
  };
}

/** Builds one nested root from functions, file inventory and empty directories. */
export function buildExplorerFileTree(
  functions: FnRecord[] = [],
  files: ScopeFileEntry[] = [],
  directories: string[] = []
): ExplorerFolderNode {
  const root = makeFolder('', '');
  for (const directory of directories || []) {
    const clean = normalizePath(directory);
    if (clean) ensureFolder(root, clean);
  }
  for (const entry of files || []) {
    const path = normalizePath(entry.path);
    if (path) ensureFile(root, path);
  }
  for (const fn of functions || []) {
    const path = normalizePath(fn.filePath || '');
    if (!path) continue;
    ensureFile(root, path).functions.push(fn);
  }
  return finalizeFolder(root);
}

/** All folder paths in the tree, used for expand/collapse-all. */
export function collectTreeFolderPaths(root: ExplorerFolderNode): string[] {
  const out: string[] = [];
  const walk = (folder: ExplorerFolderNode) => {
    for (const child of folder.children) {
      if (child.kind !== 'folder') continue;
      out.push(child.path);
      walk(child);
    }
  };
  walk(root);
  return out;
}

/** Ancestor folder paths of a file or folder (inclusive for folders). */
export function ancestorFolderPaths(path: string, includeSelf = false): string[] {
  const clean = normalizePath(path);
  if (!clean) return [];
  const parts = clean.split('/').filter(Boolean);
  const out: string[] = [];
  const limit = includeSelf ? parts.length : parts.length - 1;
  let built = '';
  for (let index = 0; index < limit; index += 1) {
    built = built ? `${built}/${parts[index]}` : parts[index];
    out.push(built);
  }
  return out;
}

/** Counts functions in a folder subtree for the side count badge. */
export function treeFunctionCount(node: ExplorerTreeNode): number {
  if (node.kind === 'file') return node.functions.length;
  return node.children.reduce((sum, child) => sum + treeFunctionCount(child), 0);
}

/** Formats a badge label only when it has functions; zero counts stay hidden. */
export function functionCountBadgeLabel(count: number): string | null {
  const value = Number(count) || 0;
  return value > 0 ? formatCount(value) : null;
}

/** Resolves the deepest existing ancestor folder for inline create/rename. */
export function resolveInlineFolder(root: ExplorerFolderNode, folder: string): string {
  const wanted = normalizePath(folder);
  if (!wanted) return '';
  const existing = new Set(collectTreeFolderPaths(root));
  let current = wanted;
  while (current) {
    if (existing.has(current)) return current;
    const index = current.lastIndexOf('/');
    current = index > 0 ? current.slice(0, index) : '';
  }
  return '';
}
