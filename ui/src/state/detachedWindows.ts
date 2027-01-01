/**
 * Pure detached-window catalog, labels and switcher filtering.
 *
 * Native panel windows share the `fnscope-panel-*` label prefix. The status bar
 * and global shortcuts both read this catalog so labels, titles and chords stay
 * in one place and cannot drift between windows.
 */
import {
  API_WORKSPACE,
  API_WORKSPACE_LABEL,
  PANEL_WINDOW,
  panelWindowLabel,
} from './panelRecovery';
import { DETACHED_WINDOW_SHORTCUTS } from './shortcuts';

/** Identifiers for every window that can detach from the main shell. */
export type DetachedWindowId = 'assistant' | 'inspector' | 'api-workbench' | 'terminal';

/** Human-readable switcher tab metadata for one detached window. */
export interface DetachedWindowDescriptor {
  id: DetachedWindowId;
  label: string;
  title: string;
  shortcut: string;
}

/** Stable catalog order used by every switcher and menu. */
export const DETACHED_WINDOWS: readonly DetachedWindowDescriptor[] = [
  {
    id: 'assistant',
    label: panelWindowLabel('assistant'),
    title: 'Assistant',
    shortcut: DETACHED_WINDOW_SHORTCUTS.assistant,
  },
  {
    id: 'inspector',
    label: panelWindowLabel('inspector'),
    title: 'Inspector',
    shortcut: DETACHED_WINDOW_SHORTCUTS.inspector,
  },
  {
    id: 'api-workbench',
    label: API_WORKSPACE_LABEL,
    title: 'API Workspace',
    shortcut: DETACHED_WINDOW_SHORTCUTS['api-workbench'],
  },
  {
    id: 'terminal',
    label: panelWindowLabel('terminal'),
    title: 'Terminal',
    shortcut: DETACHED_WINDOW_SHORTCUTS.terminal,
  },
];

const PREFIX = 'fnscope-panel-';

/** Native label for one detached window id. */
export function detachedWindowLabel(id: DetachedWindowId): string {
  return DETACHED_WINDOWS.find((entry) => entry.id === id)?.label ?? `${PREFIX}${id}`;
}

/** Human title for one detached window id. */
export function detachedWindowTitle(id: DetachedWindowId): string {
  return DETACHED_WINDOWS.find((entry) => entry.id === id)?.title ?? id;
}

/** Resolve a full native label to its catalog descriptor. */
export function detachedWindowForLabel(label: string): DetachedWindowDescriptor | null {
  const trimmed = label.trim();
  return DETACHED_WINDOWS.find((entry) => entry.label === trimmed) ?? null;
}

/** Resolve a full label or short panel id (event payload) to a full label. */
export function detachedWindowLabelFromEvent(payload: unknown): string | null {
  if (typeof payload !== 'string') return null;
  const trimmed = payload.trim();
  if (!trimmed) return null;
  const candidate = trimmed.startsWith(PREFIX) ? trimmed : `${PREFIX}${trimmed}`;
  return detachedWindowForLabel(candidate)?.label ?? null;
}

/** Detached window that owns this document; null in the main window. */
export function currentDetachedWindowId(): DetachedWindowId | null {
  if (API_WORKSPACE) return 'api-workbench';
  if (PANEL_WINDOW) return PANEL_WINDOW;
  return null;
}

/**
 * Strictly normalize a list of open panel labels from storage or sync messages.
 * Non-array or non-string payloads are rejected; unknown labels are dropped and
 * the result keeps catalog order with duplicates removed.
 */
export function normalizeDetachedWindowLabels(value: unknown): string[] | null {
  if (!Array.isArray(value)) return null;
  if (!value.every((entry) => typeof entry === 'string')) return null;
  const present = new Set<string>();
  for (const entry of value) {
    const label = detachedWindowLabelFromEvent(entry);
    if (label) present.add(label);
  }
  return DETACHED_WINDOWS.map((entry) => entry.label).filter((label) => present.has(label));
}

/**
 * Tabs shown inside one window: every other open detached window, never the
 * current one (or the main window's own status bar).
 */
export function switcherWindows(
  openLabels: readonly string[],
  current: DetachedWindowId | null
): DetachedWindowDescriptor[] {
  const normalized = normalizeDetachedWindowLabels(openLabels) ?? [];
  const open = new Set(normalized);
  return DETACHED_WINDOWS.filter((entry) => entry.id !== current && open.has(entry.label));
}
