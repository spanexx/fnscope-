/**
 * Cross-window workspace sync.
 *
 * The pop-out panel is a second webview on the same loopback server, so it has
 * its own React tree. A BroadcastChannel carries the six pieces of workspace
 * identity the panel needs; malformed messages are ignored rather than trusted.
 */

/** One channel name shared by the main window and every panel window. */
export const WORKSPACE_SYNC_CHANNEL = 'fnscope-workspace-sync';

/** The workspace fields kept in step between windows. */
export interface WorkspaceSnapshot {
  scopeId: string | null;
  selectedId: string | null;
  draftSelectedIds: string[];
  schemaSelectedIds: string[];
  view: string;
  theme: string;
}

/** Messages understood on the channel. */
export type WorkspaceMessage =
  | { type: 'state'; state: WorkspaceSnapshot }
  | { type: 'hello' }
  | { type: 'panel-closed'; panel: string }
  | { type: 'open-session'; sessionId: string };

function stringArray(value: unknown): string[] | null {
  if (!Array.isArray(value)) return null;
  const entries = value.filter((entry): entry is string => typeof entry === 'string' && entry.length > 0);
  return entries.length === value.length ? entries : null;
}

/** Accept only a complete, typed snapshot; one bad field drops the message. */
export function normalizeWorkspaceSnapshot(value: unknown): WorkspaceSnapshot | null {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return null;
  const record = value as Record<string, unknown>;
  const draftIds = stringArray(record.draftSelectedIds);
  const schemaIds = stringArray(record.schemaSelectedIds);
  if (!draftIds || !schemaIds) return null;
  if (typeof record.view !== 'string' || !record.view) return null;
  if (typeof record.theme !== 'string' || !record.theme) return null;
  const scopeId =
    typeof record.scopeId === 'string' && record.scopeId.trim() ? record.scopeId.trim() : null;
  const selectedId =
    typeof record.selectedId === 'string' && record.selectedId.trim()
      ? record.selectedId.trim()
      : null;
  return { scopeId, selectedId, draftSelectedIds: draftIds, schemaSelectedIds: schemaIds, view: record.view, theme: record.theme };
}

/** Parse one channel payload; unknown message kinds are ignored. */
export function normalizeWorkspaceMessage(value: unknown): WorkspaceMessage | null {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return null;
  const record = value as Record<string, unknown>;
  if (record.type === 'hello') return { type: 'hello' };
  if (record.type === 'panel-closed' && typeof record.panel === 'string' && record.panel) {
    return { type: 'panel-closed', panel: record.panel };
  }
  if (record.type === 'open-session' && typeof record.sessionId === 'string') {
    const sessionId = record.sessionId.trim();
    return sessionId ? { type: 'open-session', sessionId } : null;
  }
  if (record.type === 'state') {
    const state = normalizeWorkspaceSnapshot(record.state);
    return state ? { type: 'state', state } : null;
  }
  return null;
}

/** A live channel handle; `post` is a no-op where BroadcastChannel is unavailable. */
export interface WorkspaceSync {
  post: (message: WorkspaceMessage) => void;
  close: () => void;
}

/** Open the shared channel and deliver parsed messages to one listener. */
export function openWorkspaceSync(
  onMessage: (message: WorkspaceMessage) => void
): WorkspaceSync {
  if (typeof BroadcastChannel === 'undefined') {
    return { post: () => {}, close: () => {} };
  }
  const channel = new BroadcastChannel(WORKSPACE_SYNC_CHANNEL);
  channel.onmessage = (event: MessageEvent) => {
    const message = normalizeWorkspaceMessage(event.data);
    if (message) onMessage(message);
  };
  return {
    post: (message) => {
      try {
        channel.postMessage(message);
      } catch {
        // A closed channel must not break the panel interaction that triggered it.
      }
    },
    close: () => {
      channel.onmessage = null;
      channel.close();
    },
  };
}

/** Posts one control message from a component that does not own the sync channel. */
export function broadcastWorkspaceMessage(message: WorkspaceMessage): void {
  if (typeof BroadcastChannel === 'undefined') return;
  let channel: BroadcastChannel | null = null;
  try {
    channel = new BroadcastChannel(WORKSPACE_SYNC_CHANNEL);
    channel.postMessage(message);
  } catch {
    // A closed or unavailable channel must not break the panel interaction.
  }
  if (channel) {
    const closing = channel;
    setTimeout(() => {
      try {
        closing.close();
      } catch {
        // Already closed.
      }
    }, 0);
  }
}
