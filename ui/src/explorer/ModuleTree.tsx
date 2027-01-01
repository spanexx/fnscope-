import React, { useEffect, useMemo, useRef, useState } from 'react';
import { ChevronDown, ChevronRight, FileCode, Folder, FolderOpen, Pencil, Trash2 } from 'lucide-react';
import EmptyState from '../components/EmptyState';
import type { FnGraph, ScopeFileEntry } from '../types/index';
import { ancestorFolderPaths, buildExplorerFileTree, collectTreeFolderPaths, functionCountBadgeLabel, resolveInlineFolder, treeFunctionCount, type ExplorerFolderNode, type ExplorerTreeNode } from './fileTree';
import { FunctionRow } from './FunctionList';
import { normalizePath } from './grouping';
import { readExplorerTreeState, writeExplorerExpansion } from './explorerTreeState';

interface ModuleTreeProps {
  graph: FnGraph | null;
  /** Full server file inventory, including files with zero parsed functions. */
  files?: ScopeFileEntry[];
  filesTruncated?: boolean;
  selectedId: string | null;
  openFile?: string | null;
  onSelect: (id: string) => void;
  onOpenFunction?: (id: string) => void;
  onOpenFile?: (path: string) => void;
  onRenameFile?: (path: string) => void;
  onDeleteFile?: (path: string) => void;
  directories?: string[];
  treeAction?: { seq: number; kind: 'expand' | 'collapse' } | null;
  /** Folder path where the inline create/rename input should render. */
  inlineFolder?: string | null;
  inlineInput?: React.ReactNode;
  scopeId?: string;
}

function toggleValue(previous: Set<string>, key: string): Set<string> {
  const next = new Set(previous);
  if (next.has(key)) next.delete(key);
  else next.add(key);
  return next;
}

/**
 * Recursive IDE-style directory tree over the real manifest and file inventory.
 * Folders nest like a normal file explorer; expansion/scroll survives unmounts.
 */
export default function ModuleTree({
  graph,
  files = [],
  filesTruncated = false,
  selectedId,
  openFile = null,
  onSelect,
  onOpenFunction,
  onOpenFile,
  onRenameFile,
  onDeleteFile,
  directories = [],
  treeAction = null,
  inlineFolder = null,
  inlineInput = null,
  scopeId = '',
}: ModuleTreeProps) {
  const initial = useMemo(() => readExplorerTreeState(scopeId), [scopeId]);
  const functions = useMemo(() => graph?.functions ?? [], [graph]);
  const [expandedFolders, setExpandedFolders] = useState<Set<string>>(() => {
    if (initial.initialized) return new Set(initial.folders);
    const selectedFile = selectedId
      ? normalizePath(functions.find((fn) => fn.id === selectedId)?.filePath || '')
      : '';
    return new Set(selectedFile ? ancestorFolderPaths(selectedFile, false) : []);
  });
  const [expandedFiles, setExpandedFiles] = useState<Set<string>>(() => {
    if (initial.initialized) return new Set(initial.files);
    return new Set(functions.map((fn) => normalizePath(fn.filePath)).filter(Boolean));
  });
  const tree = useMemo(
    () => buildExplorerFileTree(functions, files, directories),
    [functions, files, directories]
  );
  const folderPaths = useMemo(() => collectTreeFolderPaths(tree), [tree]);
  const functionFiles = useMemo(() => {
    const map = new Map<string, string>();
    for (const fn of functions) map.set(fn.id, normalizePath(fn.filePath));
    return map;
  }, [functions]);
  const inlineKey = inlineInput ? resolveInlineFolder(tree, inlineFolder ?? '') : null;
  const lastSelected = useRef(selectedId);

  useEffect(() => {
    writeExplorerExpansion(scopeId, expandedFolders, expandedFiles);
  }, [scopeId, expandedFolders, expandedFiles]);

  useEffect(() => {
    if (selectedId === lastSelected.current) return;
    lastSelected.current = selectedId;
    if (!selectedId) return;
    const filePath = functionFiles.get(selectedId);
    if (!filePath) return;
    const ancestors = ancestorFolderPaths(filePath, false);
    setExpandedFolders((previous) => {
      if (ancestors.every((path) => previous.has(path))) return previous;
      const next = new Set(previous);
      for (const path of ancestors) next.add(path);
      return next;
    });
    setExpandedFiles((previous) => new Set(previous).add(filePath));
  }, [selectedId, functionFiles]);

  useEffect(() => {
    if (inlineKey === null) return;
    const ancestors = ancestorFolderPaths(inlineKey, true);
    if (!ancestors.length) return;
    setExpandedFolders((previous) => {
      if (ancestors.every((path) => previous.has(path))) return previous;
      const next = new Set(previous);
      for (const path of ancestors) next.add(path);
      return next;
    });
  }, [inlineKey]);

  useEffect(() => {
    if (!treeAction) return;
    if (treeAction.kind === 'expand') setExpandedFolders(new Set(folderPaths));
    else {
      setExpandedFolders(new Set());
      setExpandedFiles(new Set());
    }
  }, [treeAction]);

  const toggleFolder = (path: string) => setExpandedFolders((prev) => toggleValue(prev, path));
  const toggleFile = (path: string) => setExpandedFiles((prev) => toggleValue(prev, path));

  const renderNode = (node: ExplorerTreeNode, depth: number): React.ReactNode => {
    const indent = 10 + depth * 12;
    if (node.kind === 'folder') {
      const open = expandedFolders.has(node.path);
      const folderCount = treeFunctionCount(node);
      const folderBadge = functionCountBadgeLabel(folderCount);
      return (
        <div key={`folder:${node.path}`}>
          <button
            type="button"
            data-folder-row={node.path}
            aria-expanded={open}
            onClick={() => toggleFolder(node.path)}
            style={{ paddingLeft: indent }}
            className="flex w-full items-center gap-1.5 py-1.5 pr-2 text-left transition-colors hover:bg-wash focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-accent/50 motion-reduce:transition-none"
          >
            {open ? (
              <ChevronDown className="h-3 w-3 shrink-0 text-muted" aria-hidden="true" />
            ) : (
              <ChevronRight className="h-3 w-3 shrink-0 text-muted" aria-hidden="true" />
            )}
            {open ? (
              <FolderOpen className="h-3.5 w-3.5 shrink-0 text-warn/80" aria-hidden="true" />
            ) : (
              <Folder className="h-3.5 w-3.5 shrink-0 text-warn/70" aria-hidden="true" />
            )}
            <span className="min-w-0 flex-1 truncate font-mono text-[12.5px] text-ink">
              {node.name}
            </span>
            {folderBadge ? (
              <span
                className="rounded bg-raised px-1.5 py-0.5 font-mono text-[10.5px] text-muted"
                title={`${folderCount} function${folderCount === 1 ? '' : 's'}`}
                data-folder-function-count={folderCount}
              >
                {folderBadge}
              </span>
            ) : null}
          </button>
          {inlineInput && inlineKey === node.path ? (
            <div style={{ paddingLeft: indent + 16 }} className="pb-1.5 pr-2">
              {inlineInput}
            </div>
          ) : null}
          {open ? node.children.map((child) => renderNode(child, depth + 1)) : null}
        </div>
      );
    }
    const fileOpen = expandedFiles.has(node.path);
    const isOpenFile = openFile === node.path;
    const hasFunctions = node.functions.length > 0;
    const fileCount = node.functions.length;
    const fileBadge = functionCountBadgeLabel(fileCount);
    return (
      <div key={`file:${node.path}`}>
        <div className="group flex items-center pr-2" style={{ paddingLeft: indent }}>
          {hasFunctions ? (
            <button
              type="button"
              aria-expanded={fileOpen}
              aria-label={`${fileOpen ? 'Collapse' : 'Expand'} ${node.path}`}
              onClick={() => toggleFile(node.path)}
              className="grid h-6 w-6 shrink-0 place-items-center rounded text-faint transition-colors hover:bg-wash hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 motion-reduce:transition-none"
            >
              {fileOpen ? (
                <ChevronDown className="h-2.5 w-2.5" aria-hidden="true" />
              ) : (
                <ChevronRight className="h-2.5 w-2.5" aria-hidden="true" />
              )}
            </button>
          ) : (
            <span className="h-6 w-6 shrink-0" aria-hidden="true" />
          )}
          <button
            type="button"
            data-file-row={node.path}
            aria-current={isOpenFile ? 'true' : undefined}
            onClick={() => onOpenFile?.(node.path)}
            title={node.path}
            className={`flex min-w-0 flex-1 items-center gap-1.5 rounded px-1.5 py-1 text-left transition-colors motion-reduce:transition-none focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-accent/50 ${
              isOpenFile
                ? 'bg-accent/[0.1] text-accent'
                : hasFunctions
                  ? 'text-muted hover:bg-wash hover:text-ink'
                  : 'text-muted/90 hover:bg-wash hover:text-ink'
            }`}
          >
            <FileCode
              className={`h-3 w-3 shrink-0 ${hasFunctions ? 'text-info/60' : 'text-muted/60'}`}
              aria-hidden="true"
            />
            <span className="min-w-0 flex-1 truncate font-mono text-[12.5px]">{node.name}</span>
            {fileBadge ? (
              <span
                className="font-mono text-[10.5px] text-faint"
                title={`${fileCount} function${fileCount === 1 ? '' : 's'}`}
                data-file-function-count={fileCount}
              >
                {fileBadge}
              </span>
            ) : null}
          </button>
          {onRenameFile || onDeleteFile ? (
            <span className="ml-1 flex shrink-0 items-center gap-0.5">
              {onRenameFile ? (
                <button
                  type="button"
                  data-file-rename={node.path}
                  aria-label={`Rename ${node.path}`}
                  title="Rename file"
                  onClick={(event) => {
                    event.stopPropagation();
                    onRenameFile(node.path);
                  }}
                  className="grid h-6 w-6 place-items-center rounded text-faint opacity-70 transition-colors hover:bg-wash hover:text-ink group-hover:opacity-100 focus-visible:opacity-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 motion-reduce:transition-none"
                >
                  <Pencil className="h-3 w-3" aria-hidden="true" />
                </button>
              ) : null}
              {onDeleteFile ? (
                <button
                  type="button"
                  data-file-delete={node.path}
                  aria-label={`Delete ${node.path}`}
                  title="Delete file"
                  onClick={(event) => {
                    event.stopPropagation();
                    onDeleteFile(node.path);
                  }}
                  className="grid h-6 w-6 place-items-center rounded text-faint opacity-70 transition-colors hover:bg-err/10 hover:text-err group-hover:opacity-100 focus-visible:opacity-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 motion-reduce:transition-none"
                >
                  <Trash2 className="h-3 w-3" aria-hidden="true" />
                </button>
              ) : null}
            </span>
          ) : null}
        </div>
        {fileOpen
          ? node.functions.map((fn) => (
              <FunctionRow
                key={fn.id}
                fn={fn}
                selected={fn.id === selectedId}
                onSelect={onSelect}
                onOpen={onOpenFunction}
                indent
              />
            ))
          : null}
      </div>
    );
  };

  if (!tree.children.length) {
    return (
      <div>
        {inlineInput && inlineKey === '' ? (
          <div className="px-3 pb-1 pl-6 pt-2">{inlineInput}</div>
        ) : null}
        <EmptyState
          compact
          icon={<Folder className="h-4 w-4" aria-hidden="true" />}
          title="This folder is empty"
          description="Create a file or folder to start. Files appear here immediately, even before a scan finds functions."
        />
      </div>
    );
  }

  return (
    <div className="py-1">
      {inlineInput && inlineKey === '' ? (
        <div className="px-3 pb-1 pl-6 pr-2">{inlineInput}</div>
      ) : null}
      {tree.children.map((child) => renderNode(child, 0))}
      {filesTruncated ? (
        <p className="px-3 py-2 text-[11.5px] leading-4 text-faint">
          Showing the first 5,000 files; narrow the workspace to see more.
        </p>
      ) : null}
    </div>
  );
}
