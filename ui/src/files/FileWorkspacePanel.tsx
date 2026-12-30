import React, { useRef, useState } from 'react';
import { Explorer } from '../explorer';
import type { FnGraph, ScopeDescriptor, ScopeFileEntry } from '../types/index';

interface FileWorkspacePanelProps {
  scope: ScopeDescriptor;
  graph: FnGraph | null;
  files: ScopeFileEntry[];
  filesTruncated: boolean;
  selectedId: string | null;
  openFile: string | null;
  onSelect: (id: string) => void;
  onOpenFunction: (id: string) => void;
  onOpenFile: (path: string) => void;
  onCreateFile?: (path: string, content: string) => Promise<boolean>;
  onRenameFile?: (path: string, newPath: string) => Promise<boolean>;
  onDeleteFile?: (path: string) => Promise<boolean>;
  children: React.ReactNode;
}

/** Detached file editor surface: its own explorer sidebar beside the editor. */
export default function FileWorkspacePanel({
  scope,
  graph,
  files,
  filesTruncated,
  selectedId,
  openFile,
  onSelect,
  onOpenFunction,
  onOpenFile,
  onCreateFile,
  onRenameFile,
  onDeleteFile,
  children,
}: FileWorkspacePanelProps) {
  const [search, setSearch] = useState('');
  const searchRef = useRef<HTMLInputElement>(null);
  return (
    <div className="flex h-full min-h-0 w-full" data-detached-file-workspace>
      <aside
        aria-label="Explorer"
        className="flex w-[250px] shrink-0 flex-col border-r border-line bg-surface"
      >
        <Explorer
          graph={graph}
          files={files}
          filesTruncated={filesTruncated}
          selectedId={selectedId}
          openFile={openFile}
          onSelect={onSelect}
          onOpenFunction={onOpenFunction}
          onOpenFile={onOpenFile}
          onCreateFile={onCreateFile}
          onRenameFile={onRenameFile}
          onDeleteFile={onDeleteFile}
          search={search}
          onSearchChange={setSearch}
          searchRef={searchRef}
          status={graph ? 'ready' : 'loading'}
          scope={scope}
          error={null}
          onRetry={() => undefined}
        />
      </aside>
      <div className="min-w-0 flex-1">{children}</div>
    </div>
  );
}
