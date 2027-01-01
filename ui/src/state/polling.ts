/**
 * Polling cadence shared by idle assistant and watcher surfaces.
 *
 * Live work (turn running, countdown, stop notice) keeps short intervals for
 * responsive UI; idle projects back off so an unused window does not wake
 * WebView2 and the store every second.
 */
export const LIVE_POLL_MS = 1000;
export const IDLE_POLL_MS = 15000;

/** Returns the poll interval for live vs idle project state. */
export function pollIntervalMs(live: boolean): number {
  return live ? LIVE_POLL_MS : IDLE_POLL_MS;
}

/**
 * Browser tabs already paused by the OS skip background fetches; visibility
 * listeners call load immediately again when the window returns.
 */
export function canPollInBackground(): boolean {
  return typeof document === 'undefined' || !document.hidden;
}

const ACTIVE_SESSION_STATUSES = new Set([
  'running',
  'queued',
  'working',
  'active',
  'pending',
]);

/** True for session statuses that actively change on their own. */
export function isActiveSessionStatus(status: string): boolean {
  return ACTIVE_SESSION_STATUSES.has(status.trim().toLowerCase());
}
