import React from 'react';
import { FilePlus, FolderOpen, FolderPlus, Inbox, Plus } from 'lucide-react';
import Button from './Button';
import EmptyState from './EmptyState';
import { ErrorState, LoadingState } from './StatusState';
import { workspaceLabel } from '../scope/workspaceIdentity';
import type { ScopeDescriptor, ShellStatus } from '../types/index';

export interface CanvasStatusError {
  message: string;
  detail?: string;
}

export interface CanvasStatusProps {
  status: ShellStatus;
  scope: ScopeDescriptor | null;
  error: CanvasStatusError | null;
  onRetry: () => void;
  onNewProject: () => void;
  onOpenFolder: () => void;
  openingFolder: boolean;
  desktop: boolean;
  onNewFile?: () => void;
  onNewFolder?: () => void;
  onAddSchema?: () => void;
  onAddDraft?: () => void;
}

/** Canvas states that precede a loaded graph; files remain the primary workspace. */
export default function CanvasStatus({
  status,
  scope,
  error,
  onRetry,
  onNewProject,
  onOpenFolder,
  openingFolder,
  desktop,
  onNewFile,
  onNewFolder,
  onAddSchema,
  onAddDraft,
}: CanvasStatusProps) {
  if (status === 'loading') {
    return (
      <LoadingState
        label={scope ? `Loading ${workspaceLabel(scope)}` : 'Loading workspace'}
        detail="Reading this folder from the fnscope server."
      />
    );
  }

  if (status === 'error') {
    return (
      <ErrorState
        title="This folder could not load"
        message={error?.message}
        detail={error?.detail}
        onRetry={onRetry}
      />
    );
  }

  const openFolderAction = desktop ? (
    <Button variant="secondary" onClick={onOpenFolder} disabled={openingFolder}>
      <FolderOpen className="h-3.5 w-3.5" aria-hidden="true" />
      {openingFolder ? 'Opening…' : 'Open folder'}
    </Button>
  ) : undefined;

  if (!scope) {
    return (
      <EmptyState
        icon={<FolderPlus className="h-4 w-4" aria-hidden="true" />}
        title="Welcome to fnscope"
        description="Open a folder to use as your workspace. Its real files appear right away; blueprints and scanned functions stay in the local store, while goals and skills live in .agents files on disk."
        action={
          <div className="flex flex-wrap items-center justify-center gap-2">
            <Button variant="primary" onClick={onNewProject}>
              <Plus className="h-3.5 w-3.5" aria-hidden="true" />
              New project
            </Button>
            {openFolderAction}
          </div>
        }
      />
    );
  }

  const newFileAction = onNewFile ? (
    <Button variant="primary" onClick={onNewFile}>
      <FilePlus className="h-3.5 w-3.5" aria-hidden="true" />
      New file
    </Button>
  ) : undefined;
  const newFolderAction = onNewFolder ? (
    <Button variant="secondary" onClick={onNewFolder}>
      <FolderPlus className="h-3.5 w-3.5" aria-hidden="true" />
      New folder
    </Button>
  ) : undefined;
  const schemaAction = onAddSchema ? (
    <Button variant="ghost" onClick={onAddSchema}>
      <Plus className="h-3.5 w-3.5" aria-hidden="true" />
      Add schema
    </Button>
  ) : undefined;
  const draftAction = onAddDraft ? (
    <Button variant="ghost" onClick={onAddDraft}>
      <Plus className="h-3.5 w-3.5" aria-hidden="true" />
      Add draft
    </Button>
  ) : undefined;

  return (
    <EmptyState
      icon={<Inbox className="h-4 w-4" aria-hidden="true" />}
      title="This folder is ready"
      description="Create a file or folder to start. Files stay on disk and show up in the explorer immediately; add a schema or draft only if you want blueprint records in SQLite."
      action={
        <div className="flex max-w-[520px] flex-wrap items-center justify-center gap-2">
          {newFileAction}
          {newFolderAction}
          {openFolderAction}
          {schemaAction}
          {draftAction}
        </div>
      }
    />
  );
}
