import React, { useEffect, useMemo, useState } from 'react';
import { ChevronDown, ChevronRight, FileCode, Folder, Pencil, Trash2 } from 'lucide-react';
import EmptyState from '../components/EmptyState';
import { formatCount } from '../lib/format';
import type { FnGraph, ScopeFileEntry } from '../types/index';
import { FunctionRow } from './FunctionList';
import { buildModuleTree, groupKey } from './grouping';

interface ModuleTreeProps {
  graph: FnGraph;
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
}

/**
 * Directory-shaped view of the real manifest and file inventory. Groups and
 * files start closed, but the selected function's path opens automatically so
 * the row is visible.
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
}: ModuleTreeProps) {
  const [expandedGroups, setExpandedGroups] = useState<Set<string>>(() => new Set());
  const [expandedFiles, setExpandedFiles] = useState<Set<string>>(() => new Set());
  const tree = useMemo(
    () => buildModuleTree(graph.functions || [], 1, files, directories),
    [graph, files, directories]
  );

  useEffect(() => {
    if (!treeAction) return;
    setExpandedGroups(
      treeAction.kind === 'expand' ? new Set(tree.map((group) => group.key)) : new Set()
    );
  }, [treeAction, tree]);

  const locations = useMemo(() => {
    const map = new Map<string, { group: string; file: string }>();
    for (const group of tree) {
      for (const file of group.files) {
        for (const fn of file.functions) map.set(fn.id, { group: group.key, file: file.path });
      }
    }
    return map;
  }, [tree]);

  useEffect(() => {
    if (!selectedId) return;
    const location = locations.get(selectedId);
    if (!location) return;
    setExpandedGroups((prev) => {
      if (prev.has(location.group)) return prev;
      const next = new Set(prev);
      next.add(location.group);
      return next;
    });
    setExpandedFiles((prev) => {
      if (prev.has(location.file)) return prev;
      const next = new Set(prev);
      next.add(location.file);
      return next;
    });
  }, [selectedId, locations]);

  const toggle = (
    setter: React.Dispatch<React.SetStateAction<Set<string>>>,
    key: string
  ) => {
    setter((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  };

  const inlineKey =
    inlineFolder === null
      ? null
      : inlineFolder === ''
        ? ''
        : tree.some((group) => group.key === inlineFolder)
          ? inlineFolder
          : groupKey(inlineFolder, 1);

  if (!tree.length) {
    return (
      <div>
        {inlineInput && inlineKey === '' ? (
          <div className="px-3 pb-1 pt-2">{inlineInput}</div>
        ) : null}
        <EmptyState
          compact
          icon={<Folder className="h-4 w-4" aria-hidden="true" />}
          title="No files in this scope"
          description="The manifest loaded but contains no function file paths."
        />
      </div>
    );
  }

  return (
    <div className="py-1">
      {inlineInput && inlineKey === '' ? (
        <div className="px-2 pb-1 pl-5 pr-2">{inlineInput}</div>
      ) : null}
      {tree.map((group) => {
        const open = expandedGroups.has(group.key);
        return (
          <div key={group.key}>
            <button
              type="button"
              data-folder-row={group.key}
              aria-expanded={open}
              onClick={() => toggle(setExpandedGroups, group.key)}
              className="flex w-full items-center gap-1.5 px-2.5 py-2 text-left transition-colors hover:bg-wash focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-accent/50 motion-reduce:transition-none"
            >
              {open ? (
                <ChevronDown className="h-3 w-3 shrink-0 text-muted" aria-hidden="true" />
              ) : (
                <ChevronRight className="h-3 w-3 shrink-0 text-muted" aria-hidden="true" />
              )}
              <Folder className="h-3.5 w-3.5 shrink-0 text-warn/70" aria-hidden="true" />
              <span className="min-w-0 flex-1 truncate font-mono text-[13px] text-ink">
                {group.label}
              </span>
              <span className="rounded bg-raised px-1.5 py-0.5 font-mono text-[11px] text-muted">
                {formatCount(group.functionCount)}
              </span>
            </button>
            {inlineInput && inlineKey === group.key ? (
              <div className="px-3 pb-2 pl-8">{inlineInput}</div>
            ) : null}

            {open
              ? group.files.map((file) => {
                  const fileOpen = expandedFiles.has(file.path);
                  const isOpenFile = openFile === file.path;
                  const hasFunctions = file.functions.length > 0;
                  return (
                    <div key={file.path}>
                      <div className="group flex items-center pl-5 pr-2">
                        {hasFunctions ? (
                          <button
                            type="button"
                            aria-expanded={fileOpen}
                            aria-label={`${fileOpen ? 'Collapse' : 'Expand'} ${file.path}`}
                            onClick={() => toggle(setExpandedFiles, file.path)}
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
                          data-file-row={file.path}
                          aria-current={isOpenFile ? 'true' : undefined}
                          onClick={() => onOpenFile?.(file.path)}
                          title={file.path}
                          className={`flex min-w-0 flex-1 items-center gap-1.5 rounded px-1.5 py-1.5 text-left transition-colors motion-reduce:transition-none focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-accent/50 ${
                            isOpenFile
                              ? 'bg-accent/[0.1] text-accent'
                              : hasFunctions
                                ? 'text-muted hover:bg-wash hover:text-ink'
                                : 'text-faint hover:bg-wash hover:text-muted'
                          }`}
                        >
                          <FileCode
                            className={`h-3 w-3 shrink-0 ${
                              hasFunctions ? 'text-info/60' : 'text-faint/60'
                            }`}
                            aria-hidden="true"
                          />
                          <span className="min-w-0 flex-1 truncate font-mono text-[12.5px]">
                            {file.label}
                          </span>
                          <span className="font-mono text-[11px] text-faint">
                            {formatCount(file.functionCount)}
                          </span>
                        </button>
                        {onRenameFile || onDeleteFile ? (
                          <span className="ml-1 flex shrink-0 items-center gap-0.5">
                            {onRenameFile ? (
                              <button
                                type="button"
                                data-file-rename={file.path}
                                aria-label={`Rename ${file.path}`}
                                title="Rename file"
                                onClick={(event) => {
                                  event.stopPropagation();
                                  onRenameFile(file.path);
                                }}
                                className="grid h-6 w-6 place-items-center rounded text-faint opacity-70 transition-colors hover:bg-wash hover:text-ink group-hover:opacity-100 focus-visible:opacity-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 motion-reduce:transition-none"
                              >
                                <Pencil className="h-3 w-3" aria-hidden="true" />
                              </button>
                            ) : null}
                            {onDeleteFile ? (
                              <button
                                type="button"
                                data-file-delete={file.path}
                                aria-label={`Delete ${file.path}`}
                                title="Delete file"
                                onClick={(event) => {
                                  event.stopPropagation();
                                  onDeleteFile(file.path);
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
                        ? file.functions.map((fn) => (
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
                })
              : null}
          </div>
        );
      })}
      {filesTruncated ? (
        <p className="px-3 py-2 text-[11.5px] leading-4 text-faint">
          Showing the first 5,000 files; narrow the workspace to see more.
        </p>
      ) : null}
    </div>
  );
}
