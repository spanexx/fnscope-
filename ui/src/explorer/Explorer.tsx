import React, { useEffect, useState } from 'react';
import { FolderTree, Inbox, LogIn, Plus, SearchX } from 'lucide-react';
import Button from '../components/Button';
import EmptyState from '../components/EmptyState';
import { ErrorState, LoadingState } from '../components/StatusState';
import RepoSearchModal from '../files/RepoSearchModal';
import type { EditorReveal } from '../files/editorReveal';
import { formatCount } from '../lib/format';
import { shortcutLabel } from '../state/shortcuts';
import { graphSummary } from '../graph/graph';
import type { FnGraph, ScopeDescriptor, ScopeFileEntry, ShellStatus } from '../types/index';
import { parentDirectory } from '../files/fileManagement';
import ExplorerContextMenu, { type ExplorerMenuTarget } from './ExplorerContextMenu';
import ExplorerDeleteDialog from './ExplorerDeleteDialog';
import ExplorerSearchButton from './ExplorerSearchButton';
import FileInlineInput, { type InlineMode } from './FileInlineInput';
import FunctionList, { FunctionRow } from './FunctionList';
import ModuleTree from './ModuleTree';
import Search from './Search';
import { entryPointCount, searchFunctions } from './entryPoints';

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
}

type ExplorerMode = 'entries' | 'modules';

interface InlineState {
  mode: InlineMode;
  folder: string;
  initial: string;
  renameFrom?: string;
}

/**
 * Sidebar explorer: same frame as the shell placeholder, backed by real
 * manifest data. Selection, trail and search live in App; this only renders.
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
}: ExplorerProps) {
  const [mode, setMode] = useState<ExplorerMode>('entries');
  const [showAll, setShowAll] = useState(false);
  const [inline, setInline] = useState<InlineState | null>(null);
  const [menu, setMenu] = useState<ExplorerMenuTarget | null>(null);
  const [treeAction, setTreeAction] = useState<{ seq: number; kind: 'expand' | 'collapse' } | null>(
    null
  );
  const [deleteTarget, setDeleteTarget] = useState<string | null>(null);
  const [repoSearchOpen, setRepoSearchOpen] = useState(false);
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
    window.addEventListener('fnscope:open-repo-search', openSearch);
    window.addEventListener('fnscope:explorer-new-file', openNewFile);
    window.addEventListener('fnscope:explorer-new-folder', openNewFolder);
    return () => {
      window.removeEventListener('fnscope:open-repo-search', openSearch);
      window.removeEventListener('fnscope:explorer-new-file', openNewFile);
      window.removeEventListener('fnscope:explorer-new-folder', openNewFolder);
    };
  });

  useEffect(() => {
    setShowAll(false);
  }, [search]);

  const summary = graph ? graphSummary(graph) : null;
  const entries = entryPointCount(graph);
  const matchResult = graph && query ? searchFunctions(graph, query) : null;
  const ready = status === 'ready' && Boolean(graph);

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

  return (
    <div className="flex h-full min-h-0 flex-col" onContextMenu={openContextMenu}>
      <div className="border-b border-line/70 p-3">
        <div className="mb-2 flex items-center justify-between gap-2">
          <span className="font-mono text-[11px] font-medium uppercase tracking-[0.16em] text-faint">
            Explorer
          </span>
          <span
            className="max-w-[150px] truncate font-mono text-[11.5px] text-faint"
            title={scope?.label}
          >
            {scope ? scope.id : 'no scope'}
          </span>
        </div>

        <Search
          value={search}
          onChange={onSearchChange}
          inputRef={searchRef}
          disabled={!ready}
        />

        {canManageFiles ? (
          <div className="mt-2 flex gap-1.5">
            <Button
              size="sm"
              variant="secondary"
              className="flex-1"
              data-file-new
              title={`New file (${shortcutLabel('Mod+N')})`}
              onClick={() => openCreate('file')}
            >
              <Plus className="h-3 w-3" aria-hidden="true" />
              New file
            </Button>
            <Button
              size="sm"
              variant="secondary"
              className="flex-1"
              data-folder-new
              onClick={() => openCreate('folder')}
            >
              <Plus className="h-3 w-3" aria-hidden="true" />
              New folder
            </Button>
          </div>
        ) : null}

        <ExplorerSearchButton
          disabled={!ready || !scope}
          onOpen={() => setRepoSearchOpen(true)}
        />

        {onAddSchema ? (
          <Button
            size="sm"
            variant="secondary"
            block
            className="mt-2"
            onClick={onAddSchema}
          >
            <Plus className="h-3 w-3" aria-hidden="true" />
            Add Schema
          </Button>
        ) : null}

        <div
          role="group"
          aria-label="Explorer mode"
          className="mt-2 flex rounded-md border border-line bg-raised/60 p-0.5"
        >
          <ModeButton
            active={mode === 'entries'}
            disabled={!ready}
            onClick={() => switchMode('entries')}
            icon={<LogIn className="h-3 w-3" aria-hidden="true" />}
          >
            Entry points
          </ModeButton>
          <ModeButton
            active={mode === 'modules'}
            disabled={!ready}
            onClick={() => switchMode('modules')}
            icon={<FolderTree className="h-3 w-3" aria-hidden="true" />}
          >
            Module tree
          </ModeButton>
        </div>
      </div>

      <div className="border-b border-line/60 px-3 py-2 text-[12px] text-muted">
        {summary
          ? `${formatCount(summary.functionCount)} functions \u00b7 ${formatCount(
              summary.fileCount
            )} files \u00b7 ${formatCount(entries)} entry candidates`
          : 'Waiting for the manifest'}
      </div>

      <div
        role="region"
        aria-label="Explorer results"
        className="min-h-0 flex-1 overflow-y-auto"
        aria-busy={status === 'loading'}
      >
        {inline ? (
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
          />
        ) : null}
        {status === 'loading' ? (
          <LoadingState
            label={scope ? `Loading ${scope.label}` : 'Loading workspace scopes'}
            detail="Reading the local manifest from the workspace server."
          />
        ) : status === 'error' ? (
          <ErrorState
            compact
            title="Scope could not load"
            message={error?.message}
            detail={error?.detail}
            onRetry={onRetry}
          />
        ) : status === 'empty' ? (
          <EmptyState
            compact
            icon={<Inbox className="h-4 w-4" aria-hidden="true" />}
            title="No functions in this scope"
            description="The manifest loaded but contains no function records."
          />
        ) : !scope ? (
          <EmptyState
            compact
            icon={<Inbox className="h-4 w-4" aria-hidden="true" />}
            title="No scope selected"
            description="The workspace did not list an available scope."
          />
        ) : !graph ? (
          <EmptyState
            compact
            icon={<Inbox className="h-4 w-4" aria-hidden="true" />}
            title="Manifest unavailable"
            description="The selected scope has no loaded graph."
          />
        ) : matchResult ? (
          <div role="group" aria-label="Search results">
            <div className="flex items-center justify-between px-3 pb-1 pt-2">
              <span className="text-[12px] font-semibold uppercase tracking-[0.12em] text-muted">
                Search
              </span>
              <span className="font-mono text-[11.5px] text-faint">
                {formatCount(matchResult.total)} match{matchResult.total === 1 ? '' : 'es'}
              </span>
            </div>
            {matchResult.matches.map((fn) => (
              <FunctionRow
                key={fn.id}
                fn={fn}
                selected={fn.id === selectedId}
                onSelect={onSelect}
                onOpen={onOpenFunction}
                query={query}
              />
            ))}
            {matchResult.total > matchResult.matches.length ? (
              <p className="px-3 py-2 text-[12px] leading-4 text-faint">
                Showing {formatCount(matchResult.matches.length)} of{' '}
                {formatCount(matchResult.total)}. Narrow the filter to see more.
              </p>
            ) : null}
            {matchResult.total === 0 ? (
              <EmptyState
                compact
                icon={<SearchX className="h-4 w-4" aria-hidden="true" />}
                title="No functions match"
                description={`Nothing contains \u201c${query}\u201d in this scope.`}
              />
            ) : null}
          </div>
        ) : mode === 'modules' ? (
          <ModuleTree
            graph={graph}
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
                ? (path) => setInline({ mode: 'rename', folder: '', initial: path, renameFrom: path })
                : undefined
            }
            onDeleteFile={onDeleteFile ? (path) => setDeleteTarget(path) : undefined}
            treeAction={treeAction}
          />
        ) : (
          <FunctionList
            graph={graph}
            selectedId={selectedId}
            onSelect={onSelect}
            onOpenFunction={onOpenFunction}
            showAll={showAll}
            onToggleShowAll={() => setShowAll((value) => !value)}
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
              ? () => setInline({ mode: 'rename', folder: '', initial: menu.file!, renameFrom: menu.file! })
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

interface ModeButtonProps {
  active: boolean;
  disabled: boolean;
  onClick: () => void;
  icon: React.ReactNode;
  children: React.ReactNode;
}

/** Segmented control button; aria-pressed carries the mode state. */
function ModeButton({ active, disabled, onClick, icon, children }: ModeButtonProps) {
  return (
    <button
      type="button"
      aria-pressed={active}
      disabled={disabled}
      onClick={onClick}
      className={`flex flex-1 items-center justify-center gap-1 rounded px-1.5 py-1 text-[12px] transition-colors motion-reduce:transition-none focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-50 ${
        active ? 'bg-panel text-ink shadow-sm' : 'text-muted hover:text-ink'
      }`}
    >
      {icon}
      {children}
    </button>
  );
}
