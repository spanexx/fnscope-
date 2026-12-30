import type { ViewId } from '../types/index';

/** True on Apple platforms so hints show Cmd instead of Ctrl. */
export function isMacPlatform(): boolean {
  if (typeof navigator === 'undefined') return false;
  const platform = navigator.platform || '';
  const userAgent = navigator.userAgent || '';
  return /Mac|iPhone|iPad|iPod/.test(platform) || /Mac OS X/.test(userAgent);
}

/** Never fire single-key shortcuts while the user is editing text. */
export function isTypingTarget(target: EventTarget | null): boolean {
  if (!target || !(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || target.isContentEditable;
}

/** One documented shortcut shown in the help dialog and tooltips. */
export interface ShortcutDefinition {
  id: string;
  keys: string;
  label: string;
  group: 'General' | 'Navigation' | 'Editor' | 'Assistant' | 'Terminal';
}

/** Single source of truth for user-facing shortcuts (Mod is Cmd on macOS). */
export const SHORTCUT_CATALOG: readonly ShortcutDefinition[] = [
  { id: 'shortcuts', keys: 'Mod+/', label: 'Open keyboard shortcuts', group: 'General' },
  { id: 'search', keys: 'Mod+K', label: 'Search functions and files', group: 'General' },
  { id: 'repo-search', keys: 'Mod+Shift+F', label: 'Search in repository', group: 'General' },
  { id: 'explorer', keys: 'Mod+Shift+E', label: 'Toggle the explorer', group: 'General' },
  { id: 'new-project', keys: 'Mod+Shift+N', label: 'New project', group: 'General' },
  { id: 'new-file', keys: 'Mod+N', label: 'New file in the explorer', group: 'General' },
  { id: 'open-folder', keys: 'Mod+O', label: 'Open a folder', group: 'General' },
  { id: 'terminal', keys: 'Mod+J', label: 'Toggle the terminal', group: 'General' },
  { id: 'assistant', keys: 'Mod+Shift+A', label: 'Toggle the assistant', group: 'General' },
  { id: 'view-story', keys: '1', label: 'Story view', group: 'Navigation' },
  { id: 'view-map', keys: '2', label: '1-Hop view', group: 'Navigation' },
  { id: 'view-split', keys: '3', label: 'Split view', group: 'Navigation' },
  { id: 'view-raw', keys: '4', label: 'Raw view', group: 'Navigation' },
  { id: 'view-node', keys: '5', label: 'Node view', group: 'Navigation' },
  { id: 'back', keys: 'Alt+Left', label: 'Back in call path', group: 'Navigation' },
  { id: 'escape', keys: 'Esc', label: 'Close popover, menu or drawer', group: 'Navigation' },
  { id: 'save', keys: 'Mod+S', label: 'Save the open file', group: 'Editor' },
  { id: 'save-as', keys: 'Mod+Shift+S', label: 'Save the open file to another location', group: 'Editor' },
  { id: 'quote', keys: 'Mod+Shift+L', label: 'Quote selected lines to the assistant', group: 'Editor' },
  { id: 'run', keys: 'Mod+Enter', label: 'Run the selected function', group: 'Assistant' },
  { id: 'background', keys: 'Mod+B', label: 'Move a running assistant turn to the background', group: 'Assistant' },
  { id: 'terminal-ctrlc', keys: 'Ctrl+C', label: 'Interrupt the running command', group: 'Terminal' },
  { id: 'terminal-clear', keys: 'Ctrl+L', label: 'Clear the Commands terminal log', group: 'Terminal' },
  { id: 'terminal-complete', keys: 'Tab', label: 'Complete a path or command', group: 'Terminal' },
  { id: 'terminal-history', keys: 'Up/Down', label: 'Move through command history', group: 'Terminal' },
];

/** Formats a shortcut token list for the current platform. */
export function shortcutLabel(keys: string): string {
  const mac = isMacPlatform();
  return keys
    .split('+')
    .map((part) => {
      if (part === 'Mod') return mac ? '\u2318' : 'Ctrl';
      if (part === 'Alt') return mac ? '\u2325' : 'Alt';
      if (part === 'Shift') return mac ? '\u21E7' : 'Shift';
      if (part === 'Enter') return mac ? '\u21B5' : 'Enter';
      if (part === 'Left') return mac ? '\u2190' : 'Left';
      return part;
    })
    .join(mac ? '' : '+');
}

/** Tooltip copy that teaches the shortcut alongside the action label. */
export function shortcutTitle(label: string, keys: string): string {
  return `${label} (${shortcutLabel(keys)})`;
}

/** Hint for the search shortcut shown in the sidebar. */
export function searchShortcutHint(): string {
  return shortcutLabel('Mod+K');
}

/** Hint for the invoke shortcut shown in the drawer. */
export function runShortcutHint(): string {
  return shortcutLabel('Mod+Enter');
}

/** Map a plain digit to a canvas view; other keys return null. */
export function viewForShortcut(key: string): ViewId | null {
  switch (key) {
    case '1':
      return 'story';
    case '2':
      return 'map';
    case '3':
      return 'split';
    case '4':
      return 'raw';
    case '5':
      return 'node';
    default:
      return null;
  }
}
