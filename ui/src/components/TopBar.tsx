import React, { useEffect, useRef, useState } from 'react';
import {
  ArrowLeft,
  BookOpen,
  Boxes,
  ChevronDown,
  FolderOpen,
  FolderPlus,
  Layers,
  MessageSquare,
  Moon,
  PanelLeft,
  Sun,
  Target,
  Terminal,
} from 'lucide-react';
import AppMenuBar from './AppMenuBar';
import BreadcrumbBar from './BreadcrumbBar';
import ShortcutHelpDialog from './ShortcutHelpDialog';
import { shortcutTitle } from '../state/shortcuts';
import type { Crumb } from './BreadcrumbBar';
import BrandMark from './BrandMark';
import IconButton from './IconButton';
import OperatorMark from './OperatorMark';
import ScopeSwitcher from './ScopeSwitcher';
import ViewSwitcher from './ViewSwitcher';
import WindowControls from './WindowControls';
import { useTheme } from './ThemeProvider';
import { isMacDesktop } from '../platform/desktop';
import type { FnRecord, ScopeDescriptor, ViewId } from '../types/index';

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
   * Open one project workspace section from the top-bar dropdown. Absent when
   * no project is selected, because goals, annotations and skills live inside
   * projects.
   */
  onOpenWorkspace?: (tab: 'goal' | 'annotations' | 'skill' | 'types' | 'plan') => void;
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
  onOpenWorkspace,
}: TopBarProps) {
  const { theme, toggleTheme } = useTheme();
  const nextTheme = theme === 'paper' ? 'Graphite' : 'Paper';
  const mac = isMacDesktop();
  const [workspaceMenuOpen, setWorkspaceMenuOpen] = useState(false);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  const workspaceMenuRef = useRef<HTMLDivElement>(null);
  const toolbarButton = 'inline-flex h-8 shrink-0 items-center gap-1.5 rounded-md border border-transparent px-2 text-[12.5px] font-medium text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50';
  const workspaceItems: Array<{
    id: 'goal' | 'annotations' | 'skill' | 'types' | 'plan';
    label: string;
    hint: string;
    Icon: typeof Target;
  }> = [
    { id: 'goal', label: 'Goal', hint: 'Project goal and revisions', Icon: Target },
    { id: 'annotations', label: 'Annotations', hint: 'Open, working and history', Icon: MessageSquare },
    { id: 'skill', label: 'Skills', hint: 'Project planning skills', Icon: BookOpen },
    { id: 'types', label: 'Types / Models', hint: 'Project type definitions', Icon: Boxes },
    { id: 'plan', label: 'Plan by patch', hint: 'Goal-driven patches', Icon: Layers },
  ];

  useEffect(() => {
    if (!workspaceMenuOpen) return;
    const onPointerDown = (event: PointerEvent) => {
      if (workspaceMenuRef.current?.contains(event.target as Node)) return;
      setWorkspaceMenuOpen(false);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') setWorkspaceMenuOpen(false);
    };
    window.addEventListener('pointerdown', onPointerDown, true);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.removeEventListener('pointerdown', onPointerDown, true);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [workspaceMenuOpen]);

  const toggleExplorer = () => {
    onToggleSidebar();
  };

  return (
    <>
    <div className="ws-topbar-stack" data-topbar-stack>
    <header
      className={`ws-topbar${mac ? ' ws-topbar-macos' : ''}`}
      role="banner"
      data-tauri-drag-region="deep"
      data-titlebar
    >
      <div className="flex min-w-0 items-center gap-1.5" data-titlebar-brand-group>
      <button
        type="button"
        aria-label="Toggle explorer"
        aria-expanded={sidebarOpen}
        aria-controls="fnscope-sidebar"
        title={shortcutTitle('Toggle the explorer', 'Mod+Shift+E')}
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
      </div>

      <div className="mx-0.5 hidden h-5 w-px bg-line md:block" />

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

      <div className="ml-auto flex shrink-0 items-center gap-1.5" data-titlebar-actions>
        <ViewSwitcher view={view} onChange={onChangeView} />

        <span className="mx-0.5 hidden h-5 w-px bg-line sm:block" />

        <button
          type="button"
          aria-label="New project"
          title={shortcutTitle('Create a project and design its blueprint', 'Mod+Shift+N')}
          onClick={onNewProject}
          className={toolbarButton}
        >
          <FolderPlus className="h-3.5 w-3.5" aria-hidden="true" />
          <span className="hidden lg:inline">New project</span>
        </button>

        {onOpenWorkspace ? (
          <div ref={workspaceMenuRef} className="relative shrink-0">
            <button
              type="button"
              aria-label="Workspace menu"
              aria-haspopup="menu"
              aria-expanded={workspaceMenuOpen}
              title="Open Goal, Annotations, Skills, Types / Models or Plans"
              onClick={() => setWorkspaceMenuOpen((open) => !open)}
              className={toolbarButton}
            >
              <Target className="h-3.5 w-3.5 text-accent" aria-hidden="true" />
              <span className="hidden lg:inline">Workspace</span>
              <ChevronDown className="h-3 w-3 text-faint" aria-hidden="true" />
            </button>
            {workspaceMenuOpen ? (
              <div
                role="menu"
                aria-label="Workspace sections"
                className="absolute right-0 top-full z-[95] mt-1.5 w-[240px] rounded-xl border border-line-strong bg-surface p-1.5 shadow-2xl"
              >
                {workspaceItems.map(({ id, label, hint, Icon }) => (
                  <button
                    key={id}
                    type="button"
                    role="menuitem"
                    onClick={() => {
                      setWorkspaceMenuOpen(false);
                      onOpenWorkspace(id);
                    }}
                    className="flex w-full items-start gap-2.5 rounded-lg px-2.5 py-2 text-left transition-colors hover:bg-raised focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                  >
                    <Icon className="mt-0.5 h-3.5 w-3.5 shrink-0 text-accent" aria-hidden="true" />
                    <span className="min-w-0">
                      <span className="block text-[12.5px] font-medium text-ink">{label}</span>
                      <span className="block text-[11px] leading-4 text-faint">{hint}</span>
                    </span>
                  </button>
                ))}
              </div>
            ) : null}
          </div>
        ) : null}

        <span className="mx-0.5 hidden h-5 w-px bg-line sm:block" />

        <div className="flex items-center gap-0.5 rounded-lg border border-line/70 bg-surface/70 p-0.5" data-titlebar-tools>
          {desktop ? (
            <IconButton
              label="Open folder"
              size="sm"
              onClick={onOpenFolder}
              disabled={openingFolder}
              title={shortcutTitle('Open a folder and scan it with fnscope', 'Mod+O')}
            >
              <FolderOpen className="h-3.5 w-3.5" aria-hidden="true" />
            </IconButton>
          ) : null}

          <IconButton
            label="Terminal"
            size="sm"
            aria-expanded={terminalOpen}
            active={terminalOpen}
            onClick={onToggleTerminal}
            title={shortcutTitle('Toggle the integrated terminal', 'Mod+J')}
          >
            <Terminal className="h-3.5 w-3.5" aria-hidden="true" />
          </IconButton>

          <IconButton
            label="Assistant"
            size="sm"
            aria-expanded={assistantOpen}
            aria-controls="fnscope-assistant-dock"
            active={assistantOpen}
            onClick={onToggleAssistant}
            title={shortcutTitle('Ask about the function, input or step you are looking at', 'Mod+Shift+A')}
          >
            <OperatorMark size={15} className="text-accent" />
          </IconButton>

          <IconButton
            label={`Switch to ${nextTheme} palette`}
            size="sm"
            aria-pressed={theme === 'graphite'}
            onClick={toggleTheme}
            title={`Switch to ${nextTheme}`}
          >
            {theme === 'paper' ? (
              <Moon className="h-3.5 w-3.5" aria-hidden="true" />
            ) : (
              <Sun className="h-3.5 w-3.5" aria-hidden="true" />
            )}
          </IconButton>
        </div>
      </div>

      <WindowControls />
    </header>
      <AppMenuBar
        desktop={desktop}
        sidebarOpen={sidebarOpen}
        openingFolder={openingFolder}
        view={view}
        onChangeView={onChangeView}
        onNewProject={onNewProject}
        onOpenFolder={onOpenFolder}
        onToggleSidebar={onToggleSidebar}
        onToggleTerminal={onToggleTerminal}
        onToggleAssistant={onToggleAssistant}
        onOpenShortcuts={() => setShortcutsOpen(true)}
      />
    </div>
    <ShortcutHelpDialog open={shortcutsOpen} onClose={() => setShortcutsOpen(false)} />
    </>
  );
}
