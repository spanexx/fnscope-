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
 * Open one native panel window on the same loopback origin. The caller supplies
 * the full URL so the pop-out can carry its panel id and current focus.
 */
export async function createPanelWindow(
  label: string,
  url: string,
  title: string
): Promise<boolean> {
  const internals = bridge();
  if (!internals) return false;
  try {
    await internals.invoke('plugin:webview|create_webview_window', {
      options: {
        label,
        url,
        title,
        width: 520,
        height: 720,
        minWidth: 320,
        minHeight: 260,
        resizable: true,
        focus: true,
      },
    });
    return true;
  } catch {
    return false;
  }
}
