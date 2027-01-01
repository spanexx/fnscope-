/** Guards that keep desktop/webview browser chrome shortcuts out of fnscope. */
import { globalShortcutForEvent, shouldIgnoreGlobalShortcut } from './shortcuts';

/** Minimal keyboard event shape used by the pure shortcut classifier. */
export interface ShortcutLike {
  key: string;
  ctrlKey?: boolean;
  metaKey?: boolean;
  shiftKey?: boolean;
  altKey?: boolean;
}

/** True for browser-chrome shortcuts (downloads/history/print/devtools/tab actions). */
export function isBrowserChromeShortcut(event: ShortcutLike): boolean {
  const key = event.key.toLowerCase();
  if (event.key === 'F12') return true;
  if (event.altKey && (event.key === 'ArrowLeft' || event.key === 'ArrowRight')) return true;
  const command = Boolean(event.ctrlKey || event.metaKey);
  if (!command) return false;
  if (event.shiftKey) return ['i', 'j', 'c', 'delete', 'p', 't'].includes(key);
  return ['j', 'h', 'p', 'u', 'd', 't'].includes(key);
}

/** True when the event target is a native text-editing control. */
export function isEditableTarget(target: EventTarget | null): boolean {
  const element = target as HTMLElement | null;
  return Boolean(element?.closest?.('input, textarea, select, [contenteditable="true"]'));
}

/** Prevents browser chrome shortcuts while letting app handlers opt into Ctrl+J/Alt history. */
export function blockBrowserChromeShortcut(
  event: KeyboardEvent,
  options: { allowCtrlJ?: boolean; allowAltHistory?: boolean } = {}
): boolean {
  const key = event.key.toLowerCase();
  if (
    options.allowAltHistory &&
    event.altKey &&
    (event.key === 'ArrowLeft' || event.key === 'ArrowRight')
  ) {
    return false;
  }
  if (options.allowCtrlJ && !event.shiftKey && key === 'j' && (event.ctrlKey || event.metaKey)) {
    return false;
  }
  if (!isBrowserChromeShortcut(event)) return false;
  event.preventDefault();
  event.stopPropagation();
  return true;
}

/** Installs browser-chrome suppression for standalone windows like the API workspace. */
export function installWebviewShortcutGuard(
  options: { allowCtrlJ?: boolean; blockContextMenu?: boolean } = {}
): () => void {
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.defaultPrevented) return;
    // GlobalShortcutHost owns fnscope's app chords even when they collide with
    // browser defaults (Ctrl+Shift+P/T); typing/modal cases still fall through
    // to the normal chrome guard so the browser default never leaks through.
    if (globalShortcutForEvent(event) && !shouldIgnoreGlobalShortcut(event)) return;
    blockBrowserChromeShortcut(event, {
      allowCtrlJ: options.allowCtrlJ,
      allowAltHistory: false,
    });
  };
  const onContextMenu = (event: MouseEvent) => {
    if (!options.blockContextMenu || isEditableTarget(event.target)) return;
    event.preventDefault();
  };
  window.addEventListener('keydown', onKeyDown, true);
  window.addEventListener('contextmenu', onContextMenu, true);
  return () => {
    window.removeEventListener('keydown', onKeyDown, true);
    window.removeEventListener('contextmenu', onContextMenu, true);
  };
}
