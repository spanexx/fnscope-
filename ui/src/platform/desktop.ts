/**
 * Desktop-shell bridge.
 *
 * The same UI is served by the browser lane, so every call here is a no-op
 * unless the Tauri runtime injected its IPC internals. Keeping the bridge local
 * avoids pulling the Tauri API package into the browser bundle.
 */

interface TauriInternals {
  invoke: (command: string, args?: unknown) => Promise<unknown>;
}

/** True only inside the Tauri webview; the browser lane has no window chrome to draw. */
export function isDesktopShell(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

/** True on the macOS build, where the traffic lights overlay the header. */
export function isMacDesktop(): boolean {
  return isDesktopShell() && /Mac/i.test(navigator.userAgent);
}

function bridge(): TauriInternals | null {
  if (!isDesktopShell()) return null;
  return (window as unknown as { __TAURI_INTERNALS__: TauriInternals }).__TAURI_INTERNALS__;
}

/** Sends a core window command; returns null when the browser lane is active. */
export async function windowCommand<T = void>(command: string): Promise<T | null> {
  const internals = bridge();
  if (!internals) return null;
  try {
    return (await internals.invoke(`plugin:window|${command}`)) as T;
  } catch {
    return null;
  }
}

/**
 * Closes the current native panel window so its header X and dock actions have
 * one real effect instead of mutating the main window's shared panel flags.
 */
export async function closePanelWindow(): Promise<boolean> {
  if (!isDesktopShell()) return false;
  await windowCommand('close');
  return true;
}

/**
 * Invokes one app command (`terminal_run`, `load_ui_state`, ...); throws in the
 * browser lane so callers can show an honest "desktop only" message.
 */
export async function desktopInvoke<T = unknown>(
  command: string,
  args?: unknown
): Promise<T> {
  const internals = bridge();
  if (!internals) throw new Error('the desktop shell is not available');
  return (await internals.invoke(command, args)) as T;
}

/**
 * Lists live native detachable panel window labels (`fnscope-panel-*`).
 * Returns an empty list in the browser lane or on older desktop binaries.
 */
export async function listPanelWindows(): Promise<string[]> {
  if (!isDesktopShell()) return [];
  try {
    const labels = await desktopInvoke<unknown>('list_panel_windows');
    if (!Array.isArray(labels)) return [];
    return labels.filter((entry): entry is string => typeof entry === 'string' && entry.length > 0);
  } catch {
    return [];
  }
}

/**
 * Brings an existing native panel window to the front, unminimizing if needed.
 * Returns false in the browser lane or when the window is no longer open.
 */
export async function focusPanelWindow(label: string): Promise<boolean> {
  if (!isDesktopShell()) return false;
  try {
    return (await desktopInvoke<boolean>('focus_panel_window', { label })) === true;
  } catch {
    return false;
  }
}

/**
 * Subscribes to native `fnscope-panel-closed` events emitted when a popped-out
 * panel window is destroyed. Returns an unsubscribe callback.
 */
export async function listenPanelClosed(
  onClosed: (panelId: string) => void
): Promise<() => void> {
  if (!isDesktopShell()) return () => {};
  const win = window as unknown as {
    __TAURI_INTERNALS__?: {
      transformCallback?: (cb: (event: { payload?: unknown }) => void) => number;
    };
  };
  const internals = bridge();
  const transform = win.__TAURI_INTERNALS__?.transformCallback;
  if (!internals || typeof transform !== 'function') return () => {};
  try {
    const handler = transform((event) => {
      if (typeof event?.payload === 'string' && event.payload) onClosed(event.payload);
    });
    const eventId = (await internals.invoke('plugin:event|listen', {
      event: 'fnscope-panel-closed',
      target: { kind: 'Any' },
      handler,
    })) as number;
    return () => {
      void internals
        .invoke('plugin:event|unlisten', { event: 'fnscope-panel-closed', eventId })
        .catch(() => {});
    };
  } catch {
    return () => {};
  }
}

/**
 * Open one native panel window on the same loopback origin. The caller supplies
 * the full URL so the pop-out can carry its panel id and current focus.
 */
export interface PanelWindowSize {
  width?: number;
  height?: number;
  minWidth?: number;
  minHeight?: number;
}

export async function createPanelWindow(
  label: string,
  url: string,
  title: string,
  size: PanelWindowSize = {}
): Promise<boolean> {
  const internals = bridge();
  if (!internals) return false;
  // The Rust command owns the explicit native chrome flags; the plugin call
  // keeps older desktop binaries working with the same decorated controls.
  try {
    await desktopInvoke('create_panel_window', {
      label,
      url,
      title,
      width: size.width ?? 520,
      height: size.height ?? 720,
      minWidth: size.minWidth ?? 320,
      minHeight: size.minHeight ?? 260,
    });
    return true;
  } catch {
    // Older desktop binaries predate create_panel_window; fall through.
  }
  try {
    await internals.invoke('plugin:webview|create_webview_window', {
      options: {
        label,
        url,
        title,
        width: size.width ?? 520,
        height: size.height ?? 720,
        minWidth: size.minWidth ?? 320,
        minHeight: size.minHeight ?? 260,
        decorations: true,
        resizable: true,
        minimizable: true,
        maximizable: true,
        closable: true,
        focus: true,
      },
    });
    return true;
  } catch {
    return false;
  }
}
