import React, { useEffect, useRef } from 'react';
import { ArrowLeft, MessageSquare, Moon, PanelLeft, Sun } from 'lucide-react';
import BreadcrumbBar from './BreadcrumbBar';
import type { Crumb } from './BreadcrumbBar';
import BrandMark from './BrandMark';
import IconButton from './IconButton';
import ScopeSwitcher from './ScopeSwitcher';
import ViewSwitcher from './ViewSwitcher';
import WindowControls from './WindowControls';
import { useTheme } from './ThemeProvider';
import { isMacDesktop } from '../lib/desktop';
import { useMediaQuery } from '../state/useMediaQuery';
import type { ScopeDescriptor, ViewId } from '../lib/types';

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
  onBack: () => void;
  backDisabled: boolean;
  sidebarOpen: boolean;
  onOpenSidebar: () => void;
  onToggleSidebar: () => void;
  assistantOpen: boolean;
  onToggleAssistant: () => void;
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
  onBack,
  backDisabled,
  sidebarOpen,
  onOpenSidebar,
  onToggleSidebar,
  assistantOpen,
  onToggleAssistant,
}: TopBarProps) {
  const { theme, toggleTheme } = useTheme();
  const nextTheme = theme === 'paper' ? 'Graphite' : 'Paper';
  const mac = isMacDesktop();
  const wideSidebar = useMediaQuery('(min-width: 980px)');
  const hoverTimer = useRef<number | null>(null);

  const cancelHoverOpen = () => {
    if (hoverTimer.current !== null) {
      window.clearTimeout(hoverTimer.current);
      hoverTimer.current = null;
    }
  };

  // Opening on hover is a wide-window affordance; narrow windows would flash a
  // modal backdrop every time the pointer crossed the brand.
  useEffect(() => {
    if (!wideSidebar) cancelHoverOpen();
  }, [wideSidebar]);

  useEffect(
    () => () => {
      if (hoverTimer.current !== null) window.clearTimeout(hoverTimer.current);
    },
    [],
  );

  const openExplorerOnHover = () => {
    if (!wideSidebar || sidebarOpen) return;
    cancelHoverOpen();
    hoverTimer.current = window.setTimeout(() => {
      hoverTimer.current = null;
      onOpenSidebar();
    }, 180);
  };

  const toggleExplorer = () => {
    cancelHoverOpen();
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
        title="Hover to open the explorer; click to toggle"
        onClick={toggleExplorer}
        onMouseEnter={openExplorerOnHover}
        onMouseLeave={cancelHoverOpen}
        onBlur={cancelHoverOpen}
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
        <BreadcrumbBar trail={trail} onSelect={onSelectTrail} />
      </div>

      <div className="flex-1 md:hidden" />

      <ViewSwitcher view={view} onChange={onChangeView} />

      <IconButton
        label="Assistant"
        aria-expanded={assistantOpen}
        aria-controls="fnscope-assistant-dock"
        active={assistantOpen}
        onClick={onToggleAssistant}
        title="Ask about the function, input or step you are looking at"
      >
        <MessageSquare className="h-4 w-4" aria-hidden="true" />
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
