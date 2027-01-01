import React from 'react';
import { FilePlus, FolderPlus, FolderTree, LogIn, Plus } from 'lucide-react';
import Button from '../components/Button';
import { workspaceLabel, workspacePathHint } from '../scope/workspaceIdentity';
import type { ScopeDescriptor } from '../types/index';
import Search from './Search';

export type ExplorerMode = 'entries' | 'modules';

interface ExplorerHeaderProps {
  scope: ScopeDescriptor | null;
  search: string;
  onSearchChange: (value: string) => void;
  searchRef: React.RefObject<HTMLInputElement>;
  searchDisabled: boolean;
  canManageFiles: boolean;
  ready: boolean;
  mode: ExplorerMode;
  onSwitchMode: (mode: ExplorerMode) => void;
  onNewFile: () => void;
  onNewFolder: () => void;
  onAddSchema?: () => void;
  showModeSwitch: boolean;
}

/** Explorer header: folder identity, search, file controls and mode switch. */
export default function ExplorerHeader({
  scope,
  search,
  onSearchChange,
  searchRef,
  searchDisabled,
  canManageFiles,
  ready,
  mode,
  onSwitchMode,
  onNewFile,
  onNewFolder,
  onAddSchema,
  showModeSwitch,
}: ExplorerHeaderProps) {
  const label = workspaceLabel(scope);
  return (
    <div className="border-b border-line/70 p-3">
      <div className="mb-2 flex items-center justify-between gap-2">
        <span className="font-mono text-[11px] font-medium uppercase tracking-[0.16em] text-faint">
          Explorer
        </span>
        <span
          data-explorer-workspace-label
          className="max-w-[150px] truncate font-mono text-[11.5px] text-muted"
          title={workspacePathHint(scope)}
        >
          {label}
        </span>
      </div>

      <Search
        value={search}
        onChange={onSearchChange}
        inputRef={searchRef}
        disabled={searchDisabled}
      />

      {canManageFiles ? (
        <div className="mt-2 flex items-center gap-1" role="group" aria-label="File actions">
          <button
            type="button"
            data-explorer-toolbar-new-file
            aria-label="New file"
            title="New file (Ctrl+N)"
            onClick={onNewFile}
            className="flex h-7 flex-1 items-center justify-center gap-1 rounded-md border border-line bg-panel text-[12px] text-ink transition-colors hover:border-line-strong hover:bg-raised focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            <FilePlus className="h-3 w-3" aria-hidden="true" />
            New file
          </button>
          <button
            type="button"
            data-explorer-toolbar-new-folder
            aria-label="New folder"
            title="New folder (Alt+N)"
            onClick={onNewFolder}
            className="flex h-7 flex-1 items-center justify-center gap-1 rounded-md border border-line bg-panel text-[12px] text-ink transition-colors hover:border-line-strong hover:bg-raised focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            <FolderPlus className="h-3 w-3" aria-hidden="true" />
            New folder
          </button>
        </div>
      ) : null}

      {onAddSchema ? (
        <Button size="sm" variant="ghost" block className="mt-1.5" onClick={onAddSchema}>
          <Plus className="h-3 w-3" aria-hidden="true" />
          Add schema
        </Button>
      ) : null}

      {showModeSwitch ? (
        <div
          role="group"
          aria-label="Explorer mode"
          className="mt-2 flex rounded-md border border-line bg-raised/60 p-0.5"
        >
          <ModeButton
            active={mode === 'entries'}
            disabled={!ready}
            onClick={() => onSwitchMode('entries')}
            icon={<LogIn className="h-3 w-3" aria-hidden="true" />}
          >
            Entry points
          </ModeButton>
          <ModeButton
            active={mode === 'modules'}
            disabled={!ready}
            onClick={() => onSwitchMode('modules')}
            icon={<FolderTree className="h-3 w-3" aria-hidden="true" />}
          >
            Files
          </ModeButton>
        </div>
      ) : null}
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
