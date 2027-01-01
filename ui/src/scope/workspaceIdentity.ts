import { formatCount } from '../lib/format';
import type { ScopeDescriptor } from '../types/index';

/** True for the registry's hash id, which is never a human folder label. */
export function isInternalScopeId(value: string): boolean {
  return /^project-[0-9a-f]{8,}$/i.test(String(value || '').trim());
}

/** Last path component for either Windows or POSIX folder paths. */
export function folderNameFromPath(path: string): string {
  const clean = String(path || '').trim().replace(/[\\/]+$/, '');
  if (!clean) return '';
  const parts = clean.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] || '';
}

/** Human folder/project label; internal ids never lead while a folder name exists. */
export function workspaceLabel(scope: ScopeDescriptor | null | undefined): string {
  if (!scope) return 'No folder open';
  const label = String(scope.label || '').trim();
  if (label && !isInternalScopeId(label) && label !== scope.id) return label;
  const folder = folderNameFromPath(scope.rootDir || '');
  if (folder && folder !== '.') return folder;
  return label || scope.rootDir || scope.id || 'Workspace';
}

/** Tooltip path for the explorer header; relative root without leaking absolute paths. */
export function workspacePathHint(scope: ScopeDescriptor | null | undefined): string {
  if (!scope) return '';
  const root = String(scope.rootDir || '').trim();
  if (root && root !== '.') return root;
  return workspaceLabel(scope);
}

/** Native window/document title for the active folder. */
export function workspaceWindowTitle(scope: ScopeDescriptor | null | undefined): string {
  if (!scope) return 'fnscope';
  const label = workspaceLabel(scope);
  return label && label !== 'No folder open' ? `${label} \u2014 fnscope` : 'fnscope';
}

/** Explorer count line: files are workspace truth even before any scan exists. */
export function workspaceSummaryLine(
  functionCount: number | null,
  fileCount: number,
  filesTruncated = false
): string {
  const files = `${formatCount(fileCount)}${filesTruncated ? '+' : ''} ${
    fileCount === 1 && !filesTruncated ? 'file' : 'files'
  }`;
  if (functionCount === null) return files;
  return `${formatCount(functionCount)} functions \u00b7 ${files}`;
}
