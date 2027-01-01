import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Check, Menu } from 'lucide-react';
import { isDesktopShell, isMacDesktop } from '../platform/desktop';
import { globalShortcutForEvent, isTypingTarget, shortcutLabel, shouldIgnoreGlobalShortcut, API_WORKSPACE_SHORTCUT, LIVE_OPERATOR_SHORTCUT, SOURCE_CONTROL_SHORTCUT, THEME_SHORTCUT, WORKSPACE_SHORTCUT } from '../state/shortcuts';
import { API_WORKSPACE, PANEL_WINDOW } from '../state/panelRecovery';
import { API_WORKSPACE_TOGGLE_EVENT, LIVE_OPERATOR_TOGGLE_EVENT, SOURCE_CONTROL_TOGGLE_EVENT, THEME_TOGGLE_EVENT, WORKSPACE_OPEN_EVENT, dispatchShortcutEvent } from '../state/shortcutEvents';
import { blockBrowserChromeShortcut, isEditableTarget } from '../state/webviewGuards';
import type { ViewId } from '../types/index';

interface AppMenuBarProps {
  desktop: boolean;
  sidebarOpen: boolean;
  openingFolder: boolean;
  view: ViewId;
  onChangeView: (view: ViewId) => void;
  onNewProject: () => void;
  onOpenFolder: () => void;
  /** Enables rename/delete active-file items for the open editor file. */
  hasOpenFile?: boolean;
  onToggleSidebar: () => void;
  onToggleTerminal: () => void;
  onToggleAssistant: () => void;
  onOpenShortcuts: () => void;
}

interface MenuItem {
  id: string;
  label?: string;
  shortcut?: string;
  checked?: boolean;
  disabled?: boolean;
  separator?: boolean;
  onSelect?: () => void;
}

type MenuId = 'file' | 'edit' | 'view' | 'help';

const VIEW_OPTIONS: Array<{ id: ViewId; label: string; shortcut: string }> = [
  { id: 'story', label: 'Story', shortcut: '1' }, { id: 'map', label: '1-Hop', shortcut: '2' }, { id: 'split', label: 'Split', shortcut: '3' }, { id: 'raw', label: 'Raw', shortcut: '4' }, { id: 'node', label: 'Node', shortcut: '5' },
];

/** Sends a menu command to the mounted editor (save / quote selection). */
function dispatchEditorCommand(command: 'save' | 'save-as' | 'quote'): void {
  window.dispatchEvent(new CustomEvent('fnscope:editor-menu', { detail: command }));
}

/** Opens the explorer's inline file/folder name input. */
function dispatchExplorerNew(kind: 'file' | 'folder'): void {
  window.dispatchEvent(new CustomEvent(`fnscope:explorer-new-${kind}`));
}

/** Opens the repository keyword search modal via the explorer listener. */
function dispatchRepoSearch(): void {
  window.dispatchEvent(new CustomEvent('fnscope:open-repo-search'));
}

/** Renames or deletes the currently open editor file through the explorer. */
function dispatchExplorerFileAction(command: 'rename-open' | 'delete-open'): void {
  window.dispatchEvent(new CustomEvent(`fnscope:explorer-${command}`));
}

/** Inline header menu row: File / Edit / View / Help, with a narrow-width trigger. */
export default function AppMenuBar({
  desktop,
  sidebarOpen,
  openingFolder,
  view,
  onChangeView,
  onNewProject,
  onOpenFolder,
  hasOpenFile = false,
  onToggleSidebar,
  onToggleTerminal,
  onToggleAssistant,
  onOpenShortcuts,
}: AppMenuBarProps) {
  // macOS always renders the native global app menu; Windows/Linux use a
  // frameless window where Tauri's native menu bar is not visible, so keep the
  // in-header File/Edit/View/Help fallback there.
  if (isMacDesktop()) return null;
  if (PANEL_WINDOW || API_WORKSPACE) return null;
  // eslint-disable-next-line react-hooks/rules-of-hooks
  const [expanded, setExpanded] = useState(false);
  const [openMenu, setOpenMenu] = useState<MenuId | null>(null);
  const rootRef = useRef<HTMLElement>(null);

  // File creation must remain reachable while the explorer sidebar is collapsed.
  const openExplorerNew = useCallback(
    (kind: 'file' | 'folder') => {
      if (!sidebarOpen) onToggleSidebar();
      dispatchExplorerNew(kind);
    },
    [onToggleSidebar, sidebarOpen]
  );

  const focusSearch = () => {
    const focusInput = () => {
      const input = document.getElementById('explorer-search') as HTMLInputElement | null;
      if (!input) return;
      input.focus();
      input.select();
    };
    if (document.getElementById('explorer-search')) {
      focusInput();
      return;
    }
    if (!sidebarOpen) onToggleSidebar();
    window.requestAnimationFrame(() => window.requestAnimationFrame(focusInput));
  };

  useEffect(() => {
    if (!expanded && !openMenu) return undefined;
    const onPointerDown = (event: PointerEvent) => {
      if (rootRef.current?.contains(event.target as Node)) return;
      setOpenMenu(null);
      setExpanded(false);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      event.stopPropagation();
      if (openMenu) setOpenMenu(null);
      else setExpanded(false);
    };
    document.addEventListener('pointerdown', onPointerDown, true);
    document.addEventListener('keydown', onKeyDown, true);
    return () => {
      document.removeEventListener('pointerdown', onPointerDown, true);
      document.removeEventListener('keydown', onKeyDown, true);
    };
  }, [expanded, openMenu]);

  useEffect(() => {
    const onContextMenu = (event: MouseEvent) => {
      if (isDesktopShell() || !isEditableTarget(event.target)) event.preventDefault();
    };
    const onKeyDown = (event: KeyboardEvent) => {
      const command = event.ctrlKey || event.metaKey;
      const key = event.key.toLowerCase();
      const desktopShell = isDesktopShell();
      if (globalShortcutForEvent(event)) {
        if (shouldIgnoreGlobalShortcut(event)) {
          blockBrowserChromeShortcut(event, { allowCtrlJ: true, allowAltHistory: true });
        }
        return;
      }
      if (blockBrowserChromeShortcut(event, { allowCtrlJ: true, allowAltHistory: true })) return;
      if (
        desktopShell &&
        (event.key === 'F5' ||
          (command && key === 'r'))
      ) {
        event.preventDefault();
        event.stopPropagation();
        return;
      }
      if (event.defaultPrevented) return;
      if (command && !event.altKey && event.shiftKey && key === 'f') {
        event.preventDefault();
        event.stopPropagation();
        dispatchRepoSearch();
        return;
      }
      if (command && !event.altKey && event.shiftKey && key === 'e') {
        event.preventDefault();
        event.stopPropagation();
        onToggleSidebar();
        return;
      }
      if (command && !event.altKey && event.shiftKey && key === 'a') {
        event.preventDefault();
        event.stopPropagation();
        onToggleAssistant();
        return;
      }
      if (command && !event.altKey && event.shiftKey && key === 'n') {
        event.preventDefault();
        event.stopPropagation();
        onNewProject();
        return;
      }
      if (command && !event.altKey && !event.shiftKey && key === 'n' && !isTypingTarget(event.target)) {
        event.preventDefault();
        event.stopPropagation();
        openExplorerNew('file');
        return;
      }
      if (event.altKey && !command && key === 'n' && !isTypingTarget(event.target)) {
        event.preventDefault();
        event.stopPropagation();
        openExplorerNew('folder');
        return;
      }
      if (command && !event.altKey && !event.shiftKey && key === 'o' && desktop) {
        event.preventDefault();
        event.stopPropagation();
        if (!openingFolder) onOpenFolder();
        return;
      }
      if (command && !event.altKey && event.key === '/') {
        event.preventDefault();
        event.stopPropagation();
        onOpenShortcuts();
      }
    };
    window.addEventListener('contextmenu', onContextMenu, true);
    window.addEventListener('keydown', onKeyDown, true);
    return () => {
      window.removeEventListener('contextmenu', onContextMenu, true);
      window.removeEventListener('keydown', onKeyDown, true);
    };
  }, [
    desktop,
    openingFolder,
    onNewProject,
    onOpenFolder,
    onOpenShortcuts,
    onToggleAssistant,
    onToggleSidebar,
    openExplorerNew,
  ]);

  const menus = useMemo(
    () =>
      [
        {
          id: 'file' as MenuId,
          label: 'File',
          items: [
            { id: 'new-project', label: 'New project', shortcut: 'Mod+Shift+N', onSelect: onNewProject },
            {
              id: 'open-folder',
              label: 'Open folder',
              shortcut: 'Mod+O',
              disabled: !desktop || openingFolder,
              onSelect: onOpenFolder,
            },
            { id: 'file-sep-1', separator: true },
            {
              id: 'save-file',
              label: 'Save active file',
              shortcut: 'Mod+S',
              onSelect: () => dispatchEditorCommand('save'),
            },
            {
              id: 'save-file-as',
              label: 'Save active file as…',
              shortcut: 'Mod+Shift+S',
              onSelect: () => dispatchEditorCommand('save-as'),
            },
            { id: 'file-sep-2', separator: true },
            {
              id: 'new-file',
              label: 'New file in explorer',
              shortcut: 'Mod+N',
              onSelect: () => openExplorerNew('file'),
            },
            {
              id: 'new-folder',
              label: 'New folder in explorer',
              shortcut: 'Alt+N',
              onSelect: () => openExplorerNew('folder'),
            },
            { id: 'file-sep-3', separator: true },
            {
              id: 'rename-active-file',
              label: 'Rename active file',
              shortcut: 'F2',
              disabled: !hasOpenFile,
              onSelect: () => dispatchExplorerFileAction('rename-open'),
            },
            {
              id: 'delete-active-file',
              label: 'Delete active file',
              shortcut: 'Delete',
              disabled: !hasOpenFile,
              onSelect: () => dispatchExplorerFileAction('delete-open'),
            },
          ] as MenuItem[],
        },
        {
          id: 'edit' as MenuId,
          label: 'Edit',
          items: [
            { id: 'search', label: 'Search in project', shortcut: 'Mod+K', onSelect: focusSearch },
            {
              id: 'repo-search',
              label: 'Search in repository',
              shortcut: 'Mod+Shift+F',
              onSelect: dispatchRepoSearch,
            },
            { id: 'edit-sep-1', separator: true },
            {
              id: 'quote-selection',
              label: 'Quote selection to assistant',
              shortcut: 'Mod+Shift+L',
              onSelect: () => dispatchEditorCommand('quote'),
            },
          ] as MenuItem[],
        },
        {
          id: 'view' as MenuId,
          label: 'View',
          items: [
            ...VIEW_OPTIONS.map((option) => ({
              id: `view-${option.id}`,
              label: `${option.label} view`,
              shortcut: option.shortcut,
              checked: view === option.id,
              onSelect: () => onChangeView(option.id),
            })),
            { id: 'view-sep-1', separator: true },
            {
              id: 'toggle-explorer',
              label: 'Toggle explorer',
              shortcut: 'Mod+Shift+E',
              checked: sidebarOpen,
              onSelect: onToggleSidebar,
            },
            {
              id: 'toggle-terminal',
              label: 'Toggle terminal',
              shortcut: 'Mod+J',
              onSelect: onToggleTerminal,
            },
            {
              id: 'toggle-assistant',
              label: 'Toggle assistant',
              shortcut: 'Mod+Shift+A',
              onSelect: onToggleAssistant,
            },
            { id: 'view-sep-2', separator: true },
            { id: 'toggle-source-control', label: 'Toggle Source Control', shortcut: SOURCE_CONTROL_SHORTCUT, onSelect: () => dispatchShortcutEvent(SOURCE_CONTROL_TOGGLE_EVENT) },
            { id: 'toggle-live-operator', label: 'Toggle Live Operator', shortcut: LIVE_OPERATOR_SHORTCUT, onSelect: () => dispatchShortcutEvent(LIVE_OPERATOR_TOGGLE_EVENT) },
            { id: 'open-api-workspace', label: 'API Workspace', shortcut: API_WORKSPACE_SHORTCUT, onSelect: () => dispatchShortcutEvent(API_WORKSPACE_TOGGLE_EVENT) },
            { id: 'open-workspace', label: 'Workspace', shortcut: WORKSPACE_SHORTCUT, onSelect: () => dispatchShortcutEvent(WORKSPACE_OPEN_EVENT) },
            { id: 'toggle-theme', label: 'Switch Theme', shortcut: THEME_SHORTCUT, onSelect: () => dispatchShortcutEvent(THEME_TOGGLE_EVENT) },
          ] as MenuItem[],
        },
        {
          id: 'help' as MenuId,
          label: 'Help',
          items: [
            {
              id: 'keyboard-shortcuts',
              label: 'Keyboard shortcuts',
              shortcut: 'Mod+/',
              onSelect: onOpenShortcuts,
            },
          ] as MenuItem[],
        },
      ] satisfies Array<{ id: MenuId; label: string; items: MenuItem[] }>,
    [desktop, hasOpenFile, onChangeView, onNewProject, onOpenFolder, onOpenShortcuts, onToggleAssistant, onToggleSidebar, onToggleTerminal, openExplorerNew, openingFolder, sidebarOpen, view]
  );

  const toggleExpanded = () => {
    setExpanded((current) => {
      if (current) setOpenMenu(null);
      return !current;
    });
  };

  return (
    <nav
      ref={rootRef}
      className="ws-inline-menu"
      role="menubar"
      aria-label="Application menu"
      data-app-menubar
    >
      <button
        type="button"
        aria-label="Application menu"
        aria-expanded={expanded}
        aria-controls="fnscope-app-menu-items"
        data-app-menu-trigger
        onClick={toggleExpanded}
        className="ws-menu-trigger h-7 w-7 shrink-0 items-center justify-center rounded-md text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
      >
        <Menu className="h-3.5 w-3.5" aria-hidden="true" />
      </button>
      <div
        id="fnscope-app-menu-items"
        className="ws-menu-items"
        data-app-menu-items
        data-open={expanded ? 'true' : 'false'}
        role="none"
      >
        {menus.map((menu) => {
          const isOpen = openMenu === menu.id;
          return (
            <div key={menu.id} className="relative" role="none">
              <button
                type="button"
                role="menuitem"
                aria-haspopup="menu"
                aria-expanded={isOpen}
                data-app-menu={menu.id}
                onClick={() => setOpenMenu((current) => (current === menu.id ? null : menu.id))}
                className={`h-[22px] rounded px-2 text-[11.5px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                  isOpen ? 'bg-raised text-ink' : 'text-muted hover:bg-raised/70 hover:text-ink'
                }`}
              >
                {menu.label}
              </button>
              {isOpen ? (
                <div
                  role="menu"
                  aria-label={`${menu.label} menu`}
                  data-app-menu-panel={menu.id}
                  className="ws-menu-panel absolute left-0 top-full z-[120] mt-1 min-w-[244px]"
                >
                  {menu.items.map((item) =>
                    item.separator ? (
                      <div key={item.id} role="separator" className="ws-menu-separator my-1 h-px" />
                    ) : (
                      <button
                        key={item.id}
                        type="button"
                        role="menuitem"
                        disabled={item.disabled}
                        data-menu-item={item.id}
                        onClick={() => {
                          setOpenMenu(null);
                          item.onSelect?.();
                        }}
                        className="ws-menu-item flex w-full items-center gap-2 rounded px-2 py-1.5 text-left text-[12px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40"
                      >
                        <span className="grid h-3.5 w-3.5 shrink-0 place-items-center text-accent">
                          {item.checked ? <Check className="h-3 w-3" aria-hidden="true" /> : null}
                        </span>
                        <span className="min-w-0 flex-1 truncate">{item.label}</span>
                        {item.shortcut ? (
                          <kbd className="shrink-0 font-mono text-[10px] text-faint">
                            {shortcutLabel(item.shortcut)}
                          </kbd>
                        ) : null}
                      </button>
                    )
                  )}
                </div>
              ) : null}
            </div>
          );
        })}
      </div>
    </nav>
  );
}
