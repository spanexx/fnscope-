import React, { useEffect, useState } from 'react';
import { FolderTree, Inbox, LogIn, Plus, Search as SearchIcon, SearchX } from 'lucide-react';
import Button from '../components/Button';
import ConfirmDialog from '../components/ConfirmDialog';
import EmptyState from '../components/EmptyState';
import { ErrorState, LoadingState } from '../components/StatusState';
import RepoSearchModal from '../files/RepoSearchModal';
import type { EditorReveal } from '../files/editorReveal';
import { formatCount } from '../lib/format';
import { shortcutLabel } from '../state/shortcuts';
import { graphSummary } from '../graph/graph';
import type { FnGraph, ScopeDescriptor, ScopeFileEntry, ShellStatus } from '../types/index';
import { fileName, suggestNewFilePath } from '../files/fileManagement';
import FileActionDialog, { type FileDialogRequest } from './FileActionDialog';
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
  filesTruncated?: boolean;
  selectedId: string | null;
  openFile?: string | null;
  onSelect: (id: string) => void;
  onOpenFunction?: (id: string) => void;
  onOpenFile?: (path: string, reveal?: EditorReveal | null) => void;
  /** Create a file and return true when the server accepted it. */
  onCreateFile?: (path: string, content: string) => Promise<boolean>;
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

/**
 * Sidebar explorer: same frame as the shell placeholder, backed by real
 * manifest data. Selection, trail and search live in App; this only renders.
 */
export default function Explorer({
  graph,
  files = [],
  filesTruncated = false,
  selectedId,
  openFile = null,
  onSelect,
  onOpenFunction,
  onOpenFile,
  onCreateFile,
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
  const [fileDialog, setFileDialog] = useState<FileDialogRequest | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<string | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [repoSearchOpen, setRepoSearchOpen] = useState(false);
  const query = search.trim();
  const canManageFiles = Boolean(scope && !scope.compatibility && onCreateFile);
  const existingPaths = files.map((entry) => entry.path);
  const removeFile = async () => {
    if (!deleteTarget || !onDeleteFile || deleting) return;
    setDeleting(true);
    const removed = await onDeleteFile(deleteTarget);
    setDeleting(false);
    if (removed) setDeleteTarget(null);
  };

  useEffect(() => {
    const openSearch = () => setRepoSearchOpen(true);
    window.addEventListener('fnscope:open-repo-search', openSearch);
    return () => window.removeEventListener('fnscope:open-repo-search', openSearch);
  }, []);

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

  return (
    <div className="flex h-full min-h-0 flex-col">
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
          <Button
            size="sm"
            variant="secondary"
            block
            className="mt-2"
            data-file-new
            onClick={() =>
              setFileDialog({ mode: 'create', initialPath: suggestNewFilePath(openFile) })
            }
          >
            <Plus className="h-3 w-3" aria-hidden="true" />
            New file
          </Button>
        ) : null}

        <button
          type="button"
          data-open-repo-search
          disabled={!ready || !scope}
          onClick={() => setRepoSearchOpen(true)}
          title={`Search the repository (${shortcutLabel('Mod+Shift+F')})`}
          className="mt-2 flex h-8 w-full items-center gap-2 rounded-md border border-line bg-panel px-2.5 text-left text-[12px] text-muted transition-colors hover:border-line-strong hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-50"
        >
          <SearchIcon className="h-3.5 w-3.5 shrink-0 text-faint" aria-hidden="true" />
          <span className="min-w-0 flex-1 truncate">Search in repository…</span>
          <kbd className="shrink-0 rounded-sm border border-line bg-raised px-1 py-0.5 font-mono text-[10px] text-faint">
            {shortcutLabel('Mod+Shift+F')}
          </kbd>
        </button>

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
            filesTruncated={filesTruncated}
            selectedId={selectedId}
            openFile={openFile}
            onSelect={onSelect}
            onOpenFunction={onOpenFunction}
            onOpenFile={onOpenFile}
            onRenameFile={
              onRenameFile
                ? (path) => setFileDialog({ mode: 'rename', path })
                : undefined
            }
            onDeleteFile={onDeleteFile ? (path) => setDeleteTarget(path) : undefined}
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
      <FileActionDialog
        request={fileDialog}
        existingPaths={existingPaths}
        onClose={() => setFileDialog(null)}
        onSubmit={async (path, content) => {
          if (!fileDialog) return false;
          const accepted =
            fileDialog.mode === 'rename'
              ? Boolean(await onRenameFile?.(fileDialog.path, path))
              : Boolean(await onCreateFile?.(path, content));
          if (accepted) setFileDialog(null);
          return accepted;
        }}
      />
      <ConfirmDialog
        open={Boolean(deleteTarget)}
        title={deleteTarget ? `Delete ${fileName(deleteTarget)}` : 'Delete file'}
        body={
          <>
            Delete <span className="font-mono text-ink">{deleteTarget}</span>? This cannot be
            undone. Open editors for this file will close.
          </>
        }
        confirmLabel="Delete"
        busy={deleting}
        onCancel={() => {
          if (!deleting) setDeleteTarget(null);
        }}
        onConfirm={() => void removeFile()}
      />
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
