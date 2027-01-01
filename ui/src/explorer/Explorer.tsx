import React, { useEffect, useRef, useState } from 'react';
import { FilePlus, Folder, FolderPlus, Inbox } from 'lucide-react';
import Button from '../components/Button';
import EmptyState from '../components/EmptyState';
import { ErrorState, LoadingState } from '../components/StatusState';
import RepoSearchModal from '../files/RepoSearchModal';
import type { EditorReveal } from '../files/editorReveal';
import { graphSummary } from '../graph/graph';
import { workspaceLabel, workspaceSummaryLine } from '../scope/workspaceIdentity';
import type { FnGraph, ScopeDescriptor, ScopeFileEntry, ShellStatus } from '../types/index';
import { parentDirectory } from '../files/fileManagement';
import ExplorerContextMenu, { type ExplorerMenuTarget } from './ExplorerContextMenu';
import ExplorerDeleteDialog from './ExplorerDeleteDialog';
import ExplorerHeader, { type ExplorerMode } from './ExplorerHeader';
import ExplorerSearchResults from './ExplorerSearchResults';
import { readExplorerTreeState, writeExplorerScroll } from './explorerTreeState';
import FileInlineInput, { type InlineMode } from './FileInlineInput';
import FunctionList from './FunctionList';
import ModuleTree from './ModuleTree';

/** Structural match for the shell's load error; avoids importing placeholder code. */
export interface ExplorerError {
  message: string;
  detail?: string;
}

export interface ExplorerProps {
  graph: FnGraph | null;
  /** Full server file inventory, including zero-function files. */
  files?: ScopeFileEntry[];
  /** Directories in the scope, including empty folders created inline. */
  directories?: string[];
  filesTruncated?: boolean;
  selectedId: string | null;
  openFile?: string | null;
  onSelect: (id: string) => void;
  onOpenFunction?: (id: string) => void;
  onOpenFile?: (path: string, reveal?: EditorReveal | null) => void;
  /** Create an empty file and return true when the server accepted it. */
  onCreateFile?: (path: string, content: string) => Promise<boolean>;
  /** Create an empty folder and return true when the server accepted it. */
  onCreateFolder?: (path: string) => Promise<boolean>;
  /** Rename/move a file and return true when the server accepted it. */
  onRenameFile?: (path: string, newPath: string) => Promise<boolean>;
  /** Delete a file (after the explorer's confirmation) and return true on success. */
  onDeleteFile?: (path: string) => Promise<boolean>;
  search: string;
  onSearchChange: (value: string) => void;
  searchRef: React.RefObject<HTMLInputElement>;
  status: ShellStatus;
  scope: ScopeDescriptor | null;
  error: ExplorerError | null;
  onRetry: () => void;
  /** Open the schema inspector with a blank draft; hidden in compatibility mode. */
  onAddSchema?: () => void;
  /** Detached file-editor explorers show files only, without the mode switch. */
  showModeSwitch?: boolean;
}

interface InlineState {
  mode: InlineMode;
  folder: string;
  initial: string;
  renameFrom?: string;
}

/**
 * Sidebar explorer: renders the real folder inventory in every state; parsed
 * functions are children/badges. Selection, trail and search live in App.
 */
export default function Explorer({
  graph,
  files = [],
  directories = [],
  filesTruncated = false,
  selectedId,
  openFile = null,
  onSelect,
  onOpenFunction,
  onOpenFile,
  onCreateFile,
  onCreateFolder,
  onRenameFile,
  onDeleteFile,
  search,
  onSearchChange,
  searchRef,
  status,
  scope,
  error,
  onRetry,
  onAddSchema,
  showModeSwitch = true,
}: ExplorerProps) {
  const [mode, setMode] = useState<ExplorerMode>('modules');
  const [showAll, setShowAll] = useState(false);
  const [inline, setInline] = useState<InlineState | null>(null);
  const [menu, setMenu] = useState<ExplorerMenuTarget | null>(null);
  const [treeAction, setTreeAction] = useState<{ seq: number; kind: 'expand' | 'collapse' } | null>(
    null
  );
  const [deleteTarget, setDeleteTarget] = useState<string | null>(null);
  const [repoSearchOpen, setRepoSearchOpen] = useState(false);
  const resultsRef = useRef<HTMLDivElement>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const treeScopeId = scope?.id ?? '';
  const query = search.trim();
  const canManageFiles = Boolean(scope && !scope.compatibility && onCreateFile);
  const existingPaths = files.map((entry) => entry.path);
  const defaultFolder = parentDirectory(openFile || '');
  const runTreeAction = (kind: 'expand' | 'collapse') => {
    setMode('modules');
    setTreeAction((previous) => ({ seq: (previous?.seq ?? 0) + 1, kind }));
  };
  const openCreate = (nextMode: 'file' | 'folder', folder = defaultFolder) => {
    if (!canManageFiles) return;
    setMode('modules');
    setInline({ mode: nextMode, folder, initial: '' });
  };

  useEffect(() => {
    const openSearch = () => setRepoSearchOpen(true);
    const openNewFile = () => openCreate('file');
    const openNewFolder = () => openCreate('folder');
    const renameOpenFile = () => {
      if (!canManageFiles || !openFile) return;
      setMode('modules');
      setInline({
        mode: 'rename',
        folder: parentDirectory(openFile),
        initial: openFile,
        renameFrom: openFile,
      });
    };
    const deleteOpenFile = () => {
      if (!canManageFiles || !openFile) return;
      setDeleteTarget(openFile);
    };
    window.addEventListener('fnscope:open-repo-search', openSearch);
    window.addEventListener('fnscope:explorer-new-file', openNewFile);
    window.addEventListener('fnscope:explorer-new-folder', openNewFolder);
    window.addEventListener('fnscope:explorer-rename-open', renameOpenFile);
    window.addEventListener('fnscope:explorer-delete-open', deleteOpenFile);
    return () => {
      window.removeEventListener('fnscope:open-repo-search', openSearch);
      window.removeEventListener('fnscope:explorer-new-file', openNewFile);
      window.removeEventListener('fnscope:explorer-new-folder', openNewFolder);
      window.removeEventListener('fnscope:explorer-rename-open', renameOpenFile);
      window.removeEventListener('fnscope:explorer-delete-open', deleteOpenFile);
    };
  });

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (!canManageFiles || !openFile || event.defaultPrevented) return;
      const target = event.target as HTMLElement | null;
      const tag = target?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || target?.isContentEditable) {
        return;
      }
      if (event.key === 'F2') {
        event.preventDefault();
        setMode('modules');
        setInline({
          mode: 'rename',
          folder: parentDirectory(openFile),
          initial: openFile,
          renameFrom: openFile,
        });
        return;
      }
      if (event.key === 'Delete' && rootRef.current?.contains(document.activeElement)) {
        event.preventDefault();
        setDeleteTarget(openFile);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [canManageFiles, openFile]);

  useEffect(() => {
    setShowAll(false);
  }, [search]);

  useEffect(() => {
    const element = resultsRef.current;
    if (!element || query || mode !== 'modules') return;
    element.scrollTop = readExplorerTreeState(treeScopeId).scrollTop;
  }, [mode, query, treeScopeId]);

  const summary = graph ? graphSummary(graph) : null;
  const totalFiles = files.length || summary?.fileCount || 0;
  const hasTreeContent =
    files.length > 0 ||
    directories.length > 0 ||
    Boolean(graph && graph.functions.length > 0);
  const showLoading = status === 'loading' && !hasTreeContent;
  const showError = status === 'error' && !hasTreeContent;
  const ready = status !== 'loading' && status !== 'error' && Boolean(scope);

  const switchMode = (next: ExplorerMode) => {
    setMode(next);
  };

  const openContextMenu = (event: React.MouseEvent) => {
    if (!canManageFiles) return;
    const target = event.target as HTMLElement;
    const fileRow = target.closest<HTMLElement>('[data-file-row]');
    const folderRow = target.closest<HTMLElement>('[data-folder-row]');
    const file = fileRow?.getAttribute('data-file-row') ?? null;
    const folder =
      folderRow?.getAttribute('data-folder-row') ?? (file ? parentDirectory(file) : defaultFolder);
    event.preventDefault();
    event.stopPropagation();
    setMenu({ x: event.clientX, y: event.clientY, folder, file });
  };

  const submitInline = async (path: string) => {
    if (!inline) return false;
    const accepted =
      inline.mode === 'rename'
        ? Boolean(await onRenameFile?.(inline.renameFrom ?? '', path))
        : inline.mode === 'folder'
          ? Boolean(await onCreateFolder?.(path))
          : Boolean(await onCreateFile?.(path, ''));
    if (accepted) setInline(null);
    return accepted;
  };

  const inlineNode = inline ? (
    <FileInlineInput
      key={`${inline.mode}:${inline.folder}:${inline.renameFrom ?? ''}`}
      mode={inline.mode}
      folder={inline.folder}
      initial={inline.initial}
      renameFrom={inline.renameFrom}
      existingPaths={existingPaths}
      existingDirectories={directories}
      onCancel={() => setInline(null)}
      onSubmit={submitInline}
      embedded
    />
  ) : null;

  const emptyActions = canManageFiles ? (
    <div className="flex flex-wrap items-center justify-center gap-2">
      <Button size="sm" variant="primary" onClick={() => openCreate('file')}>
        <FilePlus className="h-3 w-3" aria-hidden="true" />
        New file
      </Button>
      <Button size="sm" variant="secondary" onClick={() => openCreate('folder')}>
        <FolderPlus className="h-3 w-3" aria-hidden="true" />
        New folder
      </Button>
    </div>
  ) : undefined;

  return (
    <div
      ref={rootRef}
      className="flex h-full min-h-0 flex-col"
      onContextMenu={openContextMenu}
    >
      <ExplorerHeader
        scope={scope}
        search={search}
        onSearchChange={onSearchChange}
        searchRef={searchRef}
        searchDisabled={!ready}
        canManageFiles={canManageFiles}
        ready={ready}
        mode={mode}
        onSwitchMode={switchMode}
        onNewFile={() => openCreate('file')}
        onNewFolder={() => openCreate('folder')}
        onAddSchema={onAddSchema}
        showModeSwitch={showModeSwitch}
      />

      <div
        data-explorer-summary
        className="border-b border-line/60 px-3 py-2 text-[12px] text-muted"
      >
        {workspaceSummaryLine(summary ? summary.functionCount : null, totalFiles, filesTruncated)}
      </div>

      <div
        ref={resultsRef}
        role="region"
        aria-label="Explorer results"
        className="min-h-0 flex-1 overflow-y-auto"
        aria-busy={status === 'loading'}
        onScroll={(event) => writeExplorerScroll(treeScopeId, event.currentTarget.scrollTop)}
      >
        {showLoading ? (
          <LoadingState
            label={scope ? `Loading ${workspaceLabel(scope)}` : 'Loading workspace folders'}
            detail="Reading this folder from the workspace server."
          />
        ) : showError ? (
          <ErrorState
            compact
            title="Folder could not load"
            message={error?.message}
            detail={error?.detail}
            onRetry={onRetry}
          />
        ) : !scope ? (
          <EmptyState
            compact
            icon={<Inbox className="h-4 w-4" aria-hidden="true" />}
            title="No folder open"
            description="Create a new project or open a folder to browse its files."
          />
        ) : query ? (
          <ExplorerSearchResults
            graph={graph}
            scopeId={scope.id}
            query={query}
            selectedId={selectedId}
            onSelect={onSelect}
            onOpenFunction={onOpenFunction}
            onOpenFile={onOpenFile}
          />
        ) : mode === 'entries' && graph ? (
          <FunctionList
            graph={graph}
            selectedId={selectedId}
            onSelect={onSelect}
            onOpenFunction={onOpenFunction}
            showAll={showAll}
            onToggleShowAll={() => setShowAll((value) => !value)}
          />
        ) : mode === 'entries' ? (
          <EmptyState
            compact
            icon={<Folder className="h-4 w-4" aria-hidden="true" />}
            title="No functions yet"
            description="Files are shown in the Files view. Add code files and scan to attach functions."
          />
        ) : !hasTreeContent ? (
          <div>
            {inlineNode ? (
              <div className="px-3 pb-1 pl-6 pt-2">{inlineNode}</div>
            ) : null}
            <EmptyState
              compact
              icon={<Folder className="h-4 w-4" aria-hidden="true" />}
              title="This folder is empty"
              description="Create a file or folder to start. Goals and skills live as files under .agents, editable here and by your coding agents."
              action={emptyActions}
            />
          </div>
        ) : (
          <ModuleTree
            graph={graph}
            scopeId={treeScopeId}
            files={files}
            directories={directories}
            filesTruncated={filesTruncated}
            selectedId={selectedId}
            openFile={openFile}
            onSelect={onSelect}
            onOpenFunction={onOpenFunction}
            onOpenFile={onOpenFile}
            onRenameFile={
              onRenameFile
                ? (path) =>
                    setInline({
                      mode: 'rename',
                      folder: parentDirectory(path),
                      initial: path,
                      renameFrom: path,
                    })
                : undefined
            }
            onDeleteFile={onDeleteFile ? (path) => setDeleteTarget(path) : undefined}
            treeAction={treeAction}
            inlineFolder={inline?.folder ?? null}
            inlineInput={inlineNode}
          />
        )}
      </div>
      {menu ? (
        <ExplorerContextMenu
          target={menu}
          onClose={() => setMenu(null)}
          onNewFile={() => openCreate('file', menu.folder)}
          onNewFolder={() => openCreate('folder', menu.folder)}
          onRename={
            menu.file
              ? () =>
                  setInline({
                    mode: 'rename',
                    folder: parentDirectory(menu.file!),
                    initial: menu.file!,
                    renameFrom: menu.file!,
                  })
              : undefined
          }
          onDelete={menu.file ? () => setDeleteTarget(menu.file!) : undefined}
          onFind={() => setRepoSearchOpen(true)}
          onCopyPath={() => void navigator.clipboard?.writeText(menu.file ?? menu.folder)}
          onCopyRelativePath={() => void navigator.clipboard?.writeText(menu.file ?? menu.folder)}
          onExpandAll={() => runTreeAction('expand')}
          onCollapseAll={() => runTreeAction('collapse')}
        />
      ) : null}
      {deleteTarget && onDeleteFile ? (
        <ExplorerDeleteDialog
          target={deleteTarget}
          onClose={() => setDeleteTarget(null)}
          onDeleteFile={onDeleteFile}
        />
      ) : null}
      <RepoSearchModal
        open={repoSearchOpen}
        scopeId={scope?.id ?? null}
        scopeLabel={scope?.label}
        onClose={() => setRepoSearchOpen(false)}
        onOpenMatch={(path, line) =>
          onOpenFile?.(path, { fnId: `search-${line}`, startLine: line, endLine: line })
        }
      />
    </div>
  );
}
