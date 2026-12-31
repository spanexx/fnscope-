import React, { useEffect, useMemo, useRef, useState } from 'react';
import { Check } from 'lucide-react';
import { isDesktopShell } from '../platform/desktop';
import { isTypingTarget, shortcutLabel } from '../state/shortcuts';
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
  { id: 'story', label: 'Story', shortcut: '1' },
  { id: 'map', label: '1-Hop', shortcut: '2' },
  { id: 'split', label: 'Split', shortcut: '3' },
  { id: 'raw', label: 'Raw', shortcut: '4' },
  { id: 'node', label: 'Node', shortcut: '5' },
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

/** Desktop application menu row: File / Edit / View / Help with shortcut hints. */
export default function AppMenuBar({
  desktop,
  sidebarOpen,
  openingFolder,
  view,
  onChangeView,
  onNewProject,
  onOpenFolder,
  onToggleSidebar,
  onToggleTerminal,
  onToggleAssistant,
  onOpenShortcuts,
}: AppMenuBarProps) {
  const [openMenu, setOpenMenu] = useState<MenuId | null>(null);
  const rootRef = useRef<HTMLElement>(null);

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
    if (!openMenu) return undefined;
    const onPointerDown = (event: PointerEvent) => {
      if (rootRef.current?.contains(event.target as Node)) return;
      setOpenMenu(null);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.stopPropagation();
        setOpenMenu(null);
      }
    };
    document.addEventListener('pointerdown', onPointerDown, true);
    document.addEventListener('keydown', onKeyDown, true);
    return () => {
      document.removeEventListener('pointerdown', onPointerDown, true);
      document.removeEventListener('keydown', onKeyDown, true);
    };
  }, [openMenu]);

  useEffect(() => {
    const onContextMenu = (event: MouseEvent) => {
      if (isDesktopShell() || !isEditableTarget(event.target)) event.preventDefault();
    };
    const onKeyDown = (event: KeyboardEvent) => {
      const command = event.ctrlKey || event.metaKey;
      const key = event.key.toLowerCase();
      const desktopShell = isDesktopShell();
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
        dispatchExplorerNew('file');
        return;
      }
      if (event.altKey && !command && key === 'n' && !isTypingTarget(event.target)) {
        event.preventDefault();
        event.stopPropagation();
        dispatchExplorerNew('folder');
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
              onSelect: () => dispatchExplorerNew('file'),
            },
            {
              id: 'new-folder',
              label: 'New folder in explorer',
              shortcut: 'Alt+N',
              onSelect: () => dispatchExplorerNew('folder'),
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
    [desktop, onChangeView, onNewProject, onOpenFolder, onOpenShortcuts, onToggleAssistant, onToggleSidebar, onToggleTerminal, openingFolder, sidebarOpen, view]
  );

  return (
    <nav ref={rootRef} className="ws-menubar" role="menubar" aria-label="Application menu" data-app-menubar>
      {menus.map((menu) => {
        const isOpen = openMenu === menu.id;
        return (
          <div key={menu.id} className="relative">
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
                className="absolute left-0 top-full z-[120] mt-0.5 min-w-[232px] rounded-lg border border-line-strong bg-surface p-1 shadow-2xl"
              >
                {menu.items.map((item) =>
                  item.separator ? (
                    <div key={item.id} role="separator" className="my-1 h-px bg-line" />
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
                      className="flex w-full items-center gap-2 rounded px-2 py-1.5 text-left text-[12px] text-ink transition-colors hover:bg-raised focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40"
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
    </nav>
  );
}
