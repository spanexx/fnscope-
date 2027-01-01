import React, { useEffect, useState } from 'react';
import { ArrowLeft, PanelLeft } from 'lucide-react';
import AppMenuBar from './AppMenuBar';
import BreadcrumbBar from './BreadcrumbBar';
import ShortcutHelpDialog from './ShortcutHelpDialog';
import { shortcutTitle } from '../state/shortcuts';
import type { Crumb } from './BreadcrumbBar';
import BrandMark from './BrandMark';
import IconButton from './IconButton';
import OperatorMark from './OperatorMark';
import ScopeSwitcher from './ScopeSwitcher';
import ThemeSwitch from './ThemeSwitch';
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
  onToggleTerminal: () => void;
  desktop: boolean;
  openingFolder: boolean;
  onOpenFolder: () => void;
  onNewProject: () => void;
  hasOpenFile?: boolean;
}

/** Single-row Zed-style workspace header: brand, menus, scopes, call path, views, palette and window buttons. */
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
  onToggleTerminal,
  desktop,
  openingFolder,
  onOpenFolder,
  onNewProject,
  hasOpenFile = false,
}: TopBarProps) {
  const { theme, toggleTheme } = useTheme();
  const mac = isMacDesktop();
  const [shortcutsOpen, setShortcutsOpen] = useState(false);

  useEffect(() => {
    const openShortcuts = () => setShortcutsOpen(true);
    window.addEventListener('fnscope:open-shortcuts', openShortcuts);
    return () => window.removeEventListener('fnscope:open-shortcuts', openShortcuts);
  }, []);

  return (
    <>
    <header
      className={`ws-topbar${mac ? ' ws-topbar-macos' : ''}`}
      role="banner"
      data-tauri-drag-region="deep"
      data-titlebar
    >
      <div className="flex min-w-0 items-center gap-1" data-titlebar-brand-group>
      <button
        type="button"
        aria-label="Toggle explorer"
        aria-expanded={sidebarOpen}
        aria-controls="fnscope-sidebar"
        title={shortcutTitle('Toggle the explorer', 'Mod+Shift+E')}
        onClick={onToggleSidebar}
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

      <AppMenuBar
        desktop={desktop}
        sidebarOpen={sidebarOpen}
        openingFolder={openingFolder}
        view={view}
        onChangeView={onChangeView}
        onNewProject={onNewProject}
        onOpenFolder={onOpenFolder}
        hasOpenFile={hasOpenFile}
        onToggleSidebar={onToggleSidebar}
        onToggleTerminal={onToggleTerminal}
        onToggleAssistant={onToggleAssistant}
        onOpenShortcuts={() => setShortcutsOpen(true)}
      />

      <span className="mx-1 hidden h-4 w-px bg-line sm:block" />

      <ScopeSwitcher
        scopes={scopes}
        activeScope={activeScope}
        onSelect={onSelectScope}
        onRemove={onRemoveScope}
        removingId={removingScopeId}
        disabled={scopeMenuDisabled}
      />
      </div>

      <div className="mx-1 hidden h-4 w-px bg-line md:block" />

      <div className="hidden min-w-0 flex-1 items-center gap-0.5 md:flex">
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

        <div className="flex items-center gap-1 rounded-lg border border-line/70 bg-surface/70 p-0.5" data-titlebar-tools>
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

          <ThemeSwitch checked={theme === 'graphite'} onChange={toggleTheme} />
        </div>
      </div>

      <WindowControls />
    </header>
    <ShortcutHelpDialog open={shortcutsOpen} onClose={() => setShortcutsOpen(false)} />
    </>
  );
}
