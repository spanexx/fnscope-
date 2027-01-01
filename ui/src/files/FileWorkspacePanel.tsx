import React, { useRef, useState } from 'react';
import { Explorer } from '../explorer';
import ResizableSeparator from '../components/ResizableSeparator';
import { useResizableWidth } from '../components/useResizableWidth';
import type { FnGraph, ScopeDescriptor, ScopeFileEntry } from '../types/index';

const EXPLORER_DEFAULT_WIDTH = 250;
const EXPLORER_MIN_WIDTH = 200;
const EXPLORER_MAX_WIDTH = 520;
const EXPLORER_VIEWPORT_RESERVE = 200;
const EXPLORER_STORAGE_KEY = 'fnscope.fileWorkspaceExplorerWidth';

interface FileWorkspacePanelProps {
  scope: ScopeDescriptor;
  graph: FnGraph | null;
  files: ScopeFileEntry[];
  directories?: string[];
  filesTruncated: boolean;
  selectedId: string | null;
  openFile: string | null;
  onSelect: (id: string) => void;
  onOpenFunction: (id: string) => void;
  onOpenFile: (path: string) => void;
  onCreateFile?: (path: string, content: string) => Promise<boolean>;
  onCreateFolder?: (path: string) => Promise<boolean>;
  onRenameFile?: (path: string, newPath: string) => Promise<boolean>;
  onDeleteFile?: (path: string) => Promise<boolean>;
  children: React.ReactNode;
}

/** Detached file editor surface: its own explorer sidebar beside the editor. */
export default function FileWorkspacePanel({
  scope,
  graph,
  files,
  directories = [],
  filesTruncated,
  selectedId,
  openFile,
  onSelect,
  onOpenFunction,
  onOpenFile,
  onCreateFile,
  onCreateFolder,
  onRenameFile,
  onDeleteFile,
  children,
}: FileWorkspacePanelProps) {
  const [search, setSearch] = useState('');
  const searchRef = useRef<HTMLInputElement>(null);
  const explorerWidth = useResizableWidth({
    defaultWidth: EXPLORER_DEFAULT_WIDTH,
    min: EXPLORER_MIN_WIDTH,
    max: EXPLORER_MAX_WIDTH,
    reserve: EXPLORER_VIEWPORT_RESERVE,
    storageKey: EXPLORER_STORAGE_KEY,
  });
  return (
    <div className="flex h-full min-h-0 w-full" data-detached-file-workspace>
      <aside
        aria-label="Explorer"
        className="flex w-[250px] min-w-0 shrink-0 flex-col border-r border-line bg-surface"
        style={{ width: explorerWidth.width, maxWidth: 'calc(100% - 200px)' }}
      >
        <Explorer
          graph={graph}
          files={files}
          directories={directories}
          filesTruncated={filesTruncated}
          selectedId={selectedId}
          openFile={openFile}
          onSelect={onSelect}
          onOpenFunction={onOpenFunction}
          onOpenFile={onOpenFile}
          onCreateFile={onCreateFile}
          onCreateFolder={onCreateFolder}
          onRenameFile={onRenameFile}
          onDeleteFile={onDeleteFile}
          search={search}
          onSearchChange={setSearch}
          searchRef={searchRef}
          status={graph ? 'ready' : 'loading'}
          scope={scope}
          error={null}
          onRetry={() => undefined}
          showModeSwitch={false}
        />
      </aside>
      <ResizableSeparator
        {...explorerWidth.handlers}
        label="Resize explorer"
        value={explorerWidth.width}
        min={EXPLORER_MIN_WIDTH}
        max={EXPLORER_MAX_WIDTH}
        dataAttributes={{ 'data-file-workspace-resizer': 'true' }}
      />
      <div className="min-w-0 flex-1">{children}</div>
    </div>
  );
}
