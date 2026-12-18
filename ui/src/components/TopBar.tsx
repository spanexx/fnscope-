import React from 'react';
import {
  ArrowLeft,
  FolderOpen,
  FolderPlus,
  Moon,
  PanelLeft,
  Sun,
  Target,
  Terminal,
} from 'lucide-react';
import BreadcrumbBar from './BreadcrumbBar';
import type { Crumb } from './BreadcrumbBar';
import BrandMark from './BrandMark';
import IconButton from './IconButton';
import OperatorMark from './OperatorMark';
import ScopeSwitcher from './ScopeSwitcher';
import ViewSwitcher from './ViewSwitcher';
import WindowControls from './WindowControls';
import { useTheme } from './ThemeProvider';
import { isMacDesktop } from '../lib/desktop';
import type { FnRecord, ScopeDescriptor, ViewId } from '../lib/types';

interface TopBarProps {
  scopes: ScopeDescriptor[];
  activeScope: ScopeDescriptor | null;
  onSelectScope: (scopeId: string) => void;
  onRemoveScope: (scope: ScopeDescriptor) => void;
  removingScopeId: string | null;
  scopeMenuDisabled: boolean;
  view: ViewId;
  onChangeView: (view: ViewId) => void;
  trail: Crumb[];
  onSelectTrail: (index: number) => void;
  functions: FnRecord[];
  onSelectFunction: (id: string) => void;
  onBack: () => void;
  backDisabled: boolean;
  sidebarOpen: boolean;
  onToggleSidebar: () => void;
  assistantOpen: boolean;
  onToggleAssistant: () => void;
  terminalOpen: boolean;
  onToggleTerminal: () => void;
  desktop: boolean;
  openingFolder: boolean;
  onOpenFolder: () => void;
  onNewProject: () => void;
  /**
   * Open the goal workspace dialog for the active project. Absent when no
   * project is selected, because goals only exist inside projects.
   */
  onOpenGoal?: () => void;
}

/** Single workspace header: brand, scopes, call path, views, palette and window buttons. */
export default function TopBar({
  scopes,
  activeScope,
  onSelectScope,
  onRemoveScope,
  removingScopeId,
  scopeMenuDisabled,
  view,
  onChangeView,
  trail,
  onSelectTrail,
  functions,
  onSelectFunction,
  onBack,
  backDisabled,
  sidebarOpen,
  onToggleSidebar,
  assistantOpen,
  onToggleAssistant,
  terminalOpen,
  onToggleTerminal,
  desktop,
  openingFolder,
  onOpenFolder,
  onNewProject,
  onOpenGoal,
}: TopBarProps) {
  const { theme, toggleTheme } = useTheme();
  const nextTheme = theme === 'paper' ? 'Graphite' : 'Paper';
  const mac = isMacDesktop();

  const toggleExplorer = () => {
    onToggleSidebar();
  };

  return (
    <header
      className={`ws-topbar${mac ? ' ws-topbar-macos' : ''}`}
      role="banner"
      data-tauri-drag-region="deep"
    >
      <button
        type="button"
        aria-label="Toggle explorer"
        aria-expanded={sidebarOpen}
        aria-controls="fnscope-sidebar"
        title="Click to toggle the explorer"
        onClick={toggleExplorer}
        className="group grid h-9 w-9 shrink-0 place-items-center rounded-md border border-transparent transition-colors hover:border-line hover:bg-raised focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
      >
        <BrandMark className="h-8 w-8 group-hover:hidden group-focus-visible:hidden" />
        <PanelLeft
          className="hidden h-4 w-4 text-ink group-hover:block group-focus-visible:block"
          aria-hidden="true"
        />
      </button>
      <span className="ws-brand-text shrink-0 font-serif text-[18px] font-semibold tracking-[-0.01em] text-ink">
        fnscope
      </span>

      <span className="mx-1 hidden h-5 w-px bg-line sm:block" />

      <ScopeSwitcher
        scopes={scopes}
        activeScope={activeScope}
        onSelect={onSelectScope}
        onRemove={onRemoveScope}
        removingId={removingScopeId}
        disabled={scopeMenuDisabled}
      />

      <div className="mx-1 hidden h-5 w-px bg-line md:block" />

      <div className="hidden min-w-0 flex-1 items-center gap-1 md:flex">
        <IconButton label="Back in call path" size="sm" onClick={onBack} disabled={backDisabled}>
          <ArrowLeft className="h-3.5 w-3.5" aria-hidden="true" />
        </IconButton>
        <BreadcrumbBar
          trail={trail}
          onSelect={onSelectTrail}
          functions={functions}
          onSelectFunction={onSelectFunction}
        />
      </div>

      <div className="flex-1 md:hidden" />

      <ViewSwitcher view={view} onChange={onChangeView} />

      <button
        type="button"
        aria-label="New project"
        title="Create a project and design its blueprint"
        onClick={onNewProject}
        className="inline-flex h-8 shrink-0 items-center gap-1.5 rounded-md border border-line bg-panel px-2 text-[13px] font-medium text-ink transition-colors hover:border-line-strong hover:bg-raised focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
      >
        <FolderPlus className="h-3.5 w-3.5" aria-hidden="true" />
        <span className="hidden lg:inline">New project</span>
      </button>

      {onOpenGoal ? (
        <button
          type="button"
          aria-label="Goal workspace"
          title="Set this project's goal, swap planning skills and read plans by patch"
          onClick={onOpenGoal}
          className="inline-flex h-8 shrink-0 items-center gap-1.5 rounded-md border border-line bg-panel px-2 text-[13px] font-medium text-ink transition-colors hover:border-line-strong hover:bg-raised focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
        >
          <Target className="h-3.5 w-3.5 text-accent" aria-hidden="true" />
          <span className="hidden lg:inline">Goal</span>
        </button>
      ) : null}

      {desktop ? (
        <IconButton
          label="Open folder"
          onClick={onOpenFolder}
          disabled={openingFolder}
          title="Open a folder and scan it with fnscope"
        >
          <FolderOpen className="h-4 w-4" aria-hidden="true" />
        </IconButton>
      ) : null}

      <IconButton
        label="Terminal"
        aria-expanded={terminalOpen}
        active={terminalOpen}
        onClick={onToggleTerminal}
        title="Toggle the integrated terminal (Ctrl+J)"
      >
        <Terminal className="h-4 w-4" aria-hidden="true" />
      </IconButton>

      <IconButton
        label="Assistant"
        aria-expanded={assistantOpen}
        aria-controls="fnscope-assistant-dock"
        active={assistantOpen}
        onClick={onToggleAssistant}
        title="Ask about the function, input or step you are looking at"
      >
        <OperatorMark size={16} className="text-accent" />
      </IconButton>

      <IconButton
        label={`Switch to ${nextTheme} palette`}
        aria-pressed={theme === 'graphite'}
        onClick={toggleTheme}
        title={`Switch to ${nextTheme}`}
      >
        {theme === 'paper' ? (
          <Moon className="h-4 w-4" aria-hidden="true" />
        ) : (
          <Sun className="h-4 w-4" aria-hidden="true" />
        )}
      </IconButton>

      <WindowControls />
    </header>
  );
}
