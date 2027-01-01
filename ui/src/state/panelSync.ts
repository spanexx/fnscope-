/**
 * Cross-window workspace sync.
 *
 * The pop-out panel is a second webview on the same loopback server, so it has
 * its own React tree. A BroadcastChannel carries the workspace identity and
 * open-file target both windows need; malformed messages are ignored rather
 * than trusted, and stamps reject stale snapshots so selections cannot roll back.
 */
import type { EditorReveal } from '../files/editorReveal';
import type { HudPoint } from '../assistant/hud';
import { normalizeQuotedRange, type QuotedFileRange } from '../assistant/quotedRanges';
import { normalizeDetachedWindowLabels } from './detachedWindows';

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
  /** File open in the docked or detached editor; null when no file is open. */
  openFile: string | null;
  /** Function span to scroll to and highlight inside that file. */
  reveal: EditorReveal | null;
  /** Floating Live Operator visibility mirrored to every detached window. */
  liveOperatorEnabled?: boolean;
  /** Floating Live Operator checkpoint position shared across windows. */
  liveOperatorPos?: HudPoint | null;
  /** Monotonic sender stamp used to reject stale broadcasts. */
  stamp: number;
}

/** Messages understood on the channel. */
export type WorkspaceMessage =
  | { type: 'state'; state: WorkspaceSnapshot; reply?: boolean }
  | { type: 'hello' }
  | { type: 'panel-closed'; panel: string }
  | { type: 'open-session'; sessionId: string }
  | { type: 'quote-range'; range: QuotedFileRange }
  | { type: 'file-renamed'; from: string; to: string }
  | { type: 'file-removed'; path: string }
  | { type: 'detached-windows'; open: string[] };

function stringArray(value: unknown): string[] | null {
  if (!Array.isArray(value)) return null;
  const entries = value.filter((entry): entry is string => typeof entry === 'string' && entry.length > 0);
  return entries.length === value.length ? entries : null;
}

function normalizeReveal(value: unknown): EditorReveal | null {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return null;
  const record = value as Record<string, unknown>;
  const fnId = typeof record.fnId === 'string' ? record.fnId.trim() : '';
  const start = Math.floor(Number(record.startLine));
  const end = Math.floor(Number(record.endLine));
  if (!fnId || !Number.isFinite(start) || !Number.isFinite(end)) return null;
  const startLine = Math.max(1, start);
  return { fnId, startLine, endLine: Math.max(startLine, end) };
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
  const openFile =
    typeof record.openFile === 'string' && record.openFile.trim()
      ? record.openFile.trim()
      : null;
  const stamp =
    typeof record.stamp === 'number' && Number.isFinite(record.stamp) && record.stamp >= 0
      ? Math.floor(record.stamp)
      : 0;
  const liveOperatorEnabled =
    typeof record.liveOperatorEnabled === 'boolean' ? record.liveOperatorEnabled : undefined;
  let liveOperatorPos: HudPoint | null | undefined;
  if (record.liveOperatorPos === null) liveOperatorPos = null;
  else if (typeof record.liveOperatorPos === 'object' && record.liveOperatorPos !== null && !Array.isArray(record.liveOperatorPos)) {
    const point = record.liveOperatorPos as Record<string, unknown>;
    if (typeof point.x === 'number' && Number.isFinite(point.x) && typeof point.y === 'number' && Number.isFinite(point.y)) {
      liveOperatorPos = { x: Math.round(point.x), y: Math.round(point.y) };
    }
  }
  return {
    scopeId,
    selectedId,
    draftSelectedIds: draftIds,
    schemaSelectedIds: schemaIds,
    view: record.view,
    theme: record.theme,
    openFile,
    reveal: normalizeReveal(record.reveal),
    ...(liveOperatorEnabled === undefined ? {} : { liveOperatorEnabled }),
    ...(liveOperatorPos === undefined ? {} : { liveOperatorPos }),
    stamp,
  };
}

/** A newer stamp wins; equal stamps are accepted once for idempotent echoes. */
export function shouldAcceptWorkspaceStamp(
  currentStamp: number,
  incomingStamp: number
): boolean {
  return incomingStamp >= currentStamp;
}

/** Monotonic clock per window even when two local changes share a millisecond. */
export function nextWorkspaceStamp(currentStamp: number, now = Date.now()): number {
  return Math.max(Math.floor(currentStamp) + 1, Math.floor(now));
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
  if (record.type === 'quote-range') {
    const range = normalizeQuotedRange(record.range);
    return range ? { type: 'quote-range', range } : null;
  }
  if (record.type === 'file-renamed') {
    const from = typeof record.from === 'string' ? record.from.trim() : '';
    const to = typeof record.to === 'string' ? record.to.trim() : '';
    return from && to ? { type: 'file-renamed', from, to } : null;
  }
  if (record.type === 'file-removed') {
    const path = typeof record.path === 'string' ? record.path.trim() : '';
    return path ? { type: 'file-removed', path } : null;
  }
  if (record.type === 'detached-windows') {
    const open = normalizeDetachedWindowLabels(record.open);
    return open ? { type: 'detached-windows', open } : null;
  }
  if (record.type === 'state') {
    const state = normalizeWorkspaceSnapshot(record.state);
    if (!state) return null;
    return record.reply === true
      ? { type: 'state', state, reply: true }
      : { type: 'state', state };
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
