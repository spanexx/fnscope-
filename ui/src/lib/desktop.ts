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
