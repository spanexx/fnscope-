import type { ViewId } from '../types/index';
import type { DetachedWindowId } from './detachedWindows';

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

/** Dedicated chords for workspace actions (Mod is Cmd on macOS). */
export const SOURCE_CONTROL_SHORTCUT = 'Mod+Shift+G';
export const LIVE_OPERATOR_SHORTCUT = 'Mod+Shift+H';
export const API_WORKSPACE_SHORTCUT = 'Mod+Shift+W';
export const WORKSPACE_SHORTCUT = 'Mod+Shift+P';
export const THEME_SHORTCUT = 'Mod+Shift+T';

/** Focus chord returning to the main workspace from any detached window. */
export const MAIN_WINDOW_SHORTCUT = 'Mod+Alt+0';

/** Direct focus chords for the main window and every detachable native window. */
export const DETACHED_WINDOW_SHORTCUTS = {
  main: MAIN_WINDOW_SHORTCUT,
  assistant: 'Mod+Alt+1',
  inspector: 'Mod+Alt+2',
  'api-workbench': 'Mod+Alt+3',
  terminal: 'Mod+Alt+4',
} as const;

/** One documented shortcut shown in the help dialog and tooltips. */
export interface ShortcutDefinition {
  id: string;
  keys: string;
  label: string;
  group: 'General' | 'Navigation' | 'Editor' | 'Assistant' | 'Terminal' | 'Windows';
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
  { id: 'source-control', keys: SOURCE_CONTROL_SHORTCUT, label: 'Toggle Source Control', group: 'General' },
  { id: 'live-operator', keys: LIVE_OPERATOR_SHORTCUT, label: 'Toggle the Live Operator', group: 'General' },
  { id: 'api-workspace', keys: API_WORKSPACE_SHORTCUT, label: 'Open or focus the API workspace', group: 'General' },
  { id: 'workspace', keys: WORKSPACE_SHORTCUT, label: 'Open the project workspace', group: 'General' },
  { id: 'theme', keys: THEME_SHORTCUT, label: 'Switch theme', group: 'General' },
  { id: 'window-main', keys: DETACHED_WINDOW_SHORTCUTS.main, label: 'Focus the main window', group: 'Windows' },
  { id: 'window-assistant', keys: DETACHED_WINDOW_SHORTCUTS.assistant, label: 'Focus the Assistant window', group: 'Windows' },
  { id: 'window-inspector', keys: DETACHED_WINDOW_SHORTCUTS.inspector, label: 'Focus the Inspector window', group: 'Windows' },
  { id: 'window-api-workspace', keys: DETACHED_WINDOW_SHORTCUTS['api-workbench'], label: 'Focus the API Workspace window', group: 'Windows' },
  { id: 'window-terminal', keys: DETACHED_WINDOW_SHORTCUTS.terminal, label: 'Focus the Terminal window', group: 'Windows' },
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

/** Minimal keyboard-event shape accepted by the pure matcher. */
export interface ShortcutEventLike {
  key: string;
  code?: string;
  ctrlKey?: boolean;
  metaKey?: boolean;
  shiftKey?: boolean;
  altKey?: boolean;
}

/** True when a keyboard event matches a catalog chord; ignores extra modifiers. */
export function matchesShortcut(event: ShortcutEventLike, keys: string): boolean {
  const parts = keys.split('+');
  const token = parts[parts.length - 1];
  const wantMod = parts.includes('Mod');
  const wantShift = parts.includes('Shift');
  const wantAlt = parts.includes('Alt');
  const hasMod = Boolean(event.ctrlKey || event.metaKey);
  if (hasMod !== wantMod || Boolean(event.shiftKey) !== wantShift || Boolean(event.altKey) !== wantAlt) {
    return false;
  }
  const key = event.key.toLowerCase();
  const code = event.code ?? '';
  if (token === 'Enter') return event.key === 'Enter' || code === 'Enter';
  if (token === 'Left') return event.key === 'ArrowLeft';
  if (token === 'Tab') return event.key === 'Tab';
  if (token === '/') return event.key === '/' || code === 'Slash';
  if (/^[a-z]$/i.test(token)) return key === token.toLowerCase() || code === `Key${token.toUpperCase()}`;
  if (/^[0-9]$/.test(token)) {
    return event.key === token || code === `Digit${token}` || code === `Numpad${token}`;
  }
  return key === token.toLowerCase();
}

/** One global window action resolved from a keyboard event. */
export type GlobalShortcutAction =
  | { type: 'source-control' }
  | { type: 'live-operator' }
  | { type: 'api-workspace' }
  | { type: 'workspace' }
  | { type: 'theme' }
  | { type: 'focus-window'; windowId: DetachedWindowId | 'main' };

/** Resolve a keyboard event to one global action, or null when unbound. */
export function globalShortcutForEvent(event: ShortcutEventLike): GlobalShortcutAction | null {
  if (matchesShortcut(event, SOURCE_CONTROL_SHORTCUT)) return { type: 'source-control' };
  if (matchesShortcut(event, LIVE_OPERATOR_SHORTCUT)) return { type: 'live-operator' };
  if (matchesShortcut(event, API_WORKSPACE_SHORTCUT)) return { type: 'api-workspace' };
  if (matchesShortcut(event, WORKSPACE_SHORTCUT)) return { type: 'workspace' };
  if (matchesShortcut(event, THEME_SHORTCUT)) return { type: 'theme' };
  for (const windowId of ['main', 'assistant', 'inspector', 'api-workbench', 'terminal'] as const) {
    if (matchesShortcut(event, DETACHED_WINDOW_SHORTCUTS[windowId])) {
      return { type: 'focus-window', windowId };
    }
  }
  return null;
}

/** True when a modal dialog currently owns the document focus. */
export function hasOpenModalDialog(root?: Document | null): boolean {
  const doc = root === undefined ? (typeof document !== 'undefined' ? document : null) : root;
  return Boolean(doc?.querySelector('[role="dialog"][aria-modal="true"]'));
}

/** True when shortcut dispatch must stay out of an editor, input or modal. */
export function isShortcutBlocked(
  target: EventTarget | null,
  modalOpen = hasOpenModalDialog()
): boolean {
  if (modalOpen) return true;
  if (isTypingTarget(target)) return true;
  const element = target as HTMLElement | null;
  return Boolean(element?.closest?.('input, textarea, select, [contenteditable="true"]'));
}

/** Pure guard shared by the global shortcut host and tests. */
export function shouldIgnoreGlobalShortcut(
  event: {
    target?: EventTarget | null;
    defaultPrevented?: boolean;
    isComposing?: boolean;
  },
  modalOpen = hasOpenModalDialog()
): boolean {
  if (event.defaultPrevented || event.isComposing) return true;
  return isShortcutBlocked(event.target ?? null, modalOpen);
}
