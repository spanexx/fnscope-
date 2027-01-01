/**
 * Cross-window registry of currently detached native windows.
 *
 * Every window keeps one module-level snapshot. Native window creation/docking
 * updates it locally, Tauri's `fnscope-panel-closed` event removes destroyed
 * windows, and the existing workspace BroadcastChannel mirrors the list to every
 * other window so switcher tabs add/remove immediately.
 */
import { useEffect, useSyncExternalStore } from 'react';
import {
  isDesktopShell,
  listenPanelClosed,
  listPanelWindows,
} from '../platform/desktop';
import {
  DETACHED_WINDOWS,
  currentDetachedWindowId,
  detachedWindowLabel,
  detachedWindowLabelFromEvent,
  normalizeDetachedWindowLabels,
  switcherWindows,
  type DetachedWindowDescriptor,
  type DetachedWindowId,
} from './detachedWindows';
import {
  WORKSPACE_SYNC_CHANNEL,
  broadcastWorkspaceMessage,
  normalizeWorkspaceMessage,
} from './panelSync';

let openLabels: string[] = [];
const listeners = new Set<() => void>();
let refreshing: Promise<string[]> | null = null;

function sameLabels(left: readonly string[], right: readonly string[]): boolean {
  return left.length === right.length && left.every((value, index) => value === right[index]);
}

function publish(next: readonly string[], broadcast: boolean): string[] {
  const normalized = normalizeDetachedWindowLabels([...next]) ?? [];
  if (!sameLabels(openLabels, normalized)) {
    openLabels = normalized;
    for (const listener of listeners) listener();
    if (broadcast) broadcastWorkspaceMessage({ type: 'detached-windows', open: normalized });
  }
  return normalized;
}

/** Current known open labels (catalog order) for tests and event handlers. */
export function getDetachedWindowLabels(): string[] {
  return openLabels;
}

/** Subscribe to open-label changes; returns the unsubscribe callback. */
export function subscribeDetachedWindows(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** Record a newly opened native window and broadcast the updated list. */
export function noteDetachedWindowOpened(labelOrId: string): void {
  const label = detachedWindowLabelFromEvent(labelOrId);
  if (!label) return;
  publish([...openLabels, label], true);
}

/** Record a docked/destroyed window and broadcast the updated list. */
export function noteDetachedWindowClosed(labelOrId: string): void {
  const label = detachedWindowLabelFromEvent(labelOrId);
  if (!label) return;
  publish(openLabels.filter((entry) => entry !== label), true);
}

/** Apply a full list received from another window without re-broadcasting. */
export function applyDetachedWindowLabels(labels: readonly string[]): void {
  publish(labels, false);
}

/** Ask the native shell for the authoritative open-window list. */
export function refreshDetachedWindows(): Promise<string[]> {
  if (!isDesktopShell()) return Promise.resolve(openLabels);
  if (refreshing) return refreshing;
  refreshing = listPanelWindows()
    .then((labels) => publish(normalizeDetachedWindowLabels(labels) ?? [], true))
    .catch(() => openLabels)
    .finally(() => {
      refreshing = null;
    });
  return refreshing;
}

/** True when a label is currently registered as a live detached window. */
export function isDetachedWindowOpen(labelOrId: string): boolean {
  const label = detachedWindowLabelFromEvent(labelOrId);
  return Boolean(label && openLabels.includes(label));
}

/** Resolve one detached window descriptor by id. */
export function detachedWindowById(id: DetachedWindowId): DetachedWindowDescriptor | null {
  return DETACHED_WINDOWS.find((entry) => entry.id === id) ?? null;
}

/**
 * Keeps this window's label list in sync with native lifecycle events and the
 * workspace BroadcastChannel. Mount once per webview (WorkspaceApp/API window).
 */
export function useDetachedWindowSync(): void {
  useEffect(() => {
    let disposed = false;
    let disposeNative: (() => void) | null = null;
    let channel: BroadcastChannel | null = null;

    void refreshDetachedWindows();
    const onFocus = () => void refreshDetachedWindows();
    window.addEventListener('focus', onFocus);

    if (typeof BroadcastChannel !== 'undefined') {
      try {
        channel = new BroadcastChannel(WORKSPACE_SYNC_CHANNEL);
        channel.onmessage = (event: MessageEvent) => {
          const message = normalizeWorkspaceMessage(event.data);
          if (!message) return;
          if (message.type === 'detached-windows') {
            publish(message.open, false);
            return;
          }
          if (message.type === 'panel-closed') {
            const label = detachedWindowLabelFromEvent(message.panel);
            if (label) publish(openLabels.filter((entry) => entry !== label), false);
          }
        };
      } catch {
        channel = null;
      }
    }

    void listenPanelClosed((panelId) => {
      const label = detachedWindowLabelFromEvent(panelId);
      if (label) publish(openLabels.filter((entry) => entry !== label), true);
    }).then((dispose) => {
      if (disposed) dispose();
      else disposeNative = dispose;
    });

    const ownId = currentDetachedWindowId();
    const ownLabel = ownId ? detachedWindowLabel(ownId) : null;
    const onBeforeUnload = () => {
      if (!ownId || !ownLabel) return;
      broadcastWorkspaceMessage({ type: 'panel-closed', panel: ownId });
    };
    window.addEventListener('beforeunload', onBeforeUnload);

    return () => {
      disposed = true;
      window.removeEventListener('focus', onFocus);
      window.removeEventListener('beforeunload', onBeforeUnload);
      disposeNative?.();
      if (channel) {
        channel.onmessage = null;
        channel.close();
      }
    };
  }, []);
}

/** Reactive switcher tabs for the current detached window (or main). */
export function useDetachedWindows(
  currentWindow: DetachedWindowId | null,
  openOverride?: readonly string[]
): { openLabels: string[]; switcher: DetachedWindowDescriptor[] } {
  const open = useSyncExternalStore(
    subscribeDetachedWindows,
    getDetachedWindowLabels,
    getDetachedWindowLabels
  );
  const labels = openOverride ? (normalizeDetachedWindowLabels([...openOverride]) ?? []) : open;
  return { openLabels: labels, switcher: switcherWindows(labels, currentWindow) };
}
