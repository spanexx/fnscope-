/**
 * Pure recovery rules for detachable panels (`assistant`, `terminal`, `inspector`).
 *
 * A panel left in `window` mode after a crash, shutdown or missed close event
 * has no native window to render into. Reconciling saved modes against the live
 * native window labels restores orphaned panels back to the dock.
 */
import type { PanelId, PanelStates } from './uiState';

/** Stable native window label prefix shared with the Tauri desktop shell. */
export const PANEL_WINDOW_PREFIX = 'fnscope-panel-';

/** The panel a native pop-out window was asked to show; null in the main window. */
export function readPanelWindow(): PanelId | null {
  if (typeof window === 'undefined') return null;
  const value = new URLSearchParams(window.location.search).get('panel');
  return value === 'assistant' || value === 'terminal' || value === 'inspector' ? value : null;
}

/** The selected block or file encoded for a pop-out URL. */
export function readPanelSelection(): { kind: string; id: string } | null {
  if (typeof window === 'undefined') return null;
  const params = new URLSearchParams(window.location.search);
  const kind = params.get('kind');
  const id = params.get('id');
  return kind && id ? { kind, id } : null;
}

/** Panel window id for this document; null in the main workspace window. */
export const PANEL_WINDOW = readPanelWindow();

/** Pop-out target encoded in the URL query, when this is a panel window. */
export const PANEL_SELECTION = PANEL_WINDOW ? readPanelSelection() : null;

/** Scope id requested by a pop-out window. */
export const PANEL_SCOPE =
  PANEL_WINDOW && typeof window !== 'undefined'
    ? new URLSearchParams(window.location.search).get('scope')
    : null;

/** All detachable panel ids handled by reconciliation. */
export const DETACHABLE_PANEL_IDS: readonly PanelId[] = ['assistant', 'terminal', 'inspector'];

/** Result of reconciling saved panel modes against open native window labels. */
export interface PanelRecoveryResult {
  panels: PanelStates;
  changed: boolean;
  recoveredIds: PanelId[];
}

/** Native Tauri window label for one detachable panel id. */
export function panelWindowLabel(panelId: PanelId): string {
  return `${PANEL_WINDOW_PREFIX}${panelId}`;
}

/** Extracts the detachable panel id from a native window label, if it matches. */
export function panelIdFromWindowLabel(label: string): PanelId | null {
  if (!label.startsWith(PANEL_WINDOW_PREFIX)) return null;
  const candidate = label.slice(PANEL_WINDOW_PREFIX.length);
  return DETACHABLE_PANEL_IDS.includes(candidate as PanelId) ? (candidate as PanelId) : null;
}

/**
 * Docks every panel whose saved mode is `window` when its native window label
 * is absent from `openLabels`.
 */
export function reconcilePanelModes(
  panels: PanelStates,
  openLabels: readonly string[]
): PanelRecoveryResult {
  const openSet = new Set(openLabels);
  let changed = false;
  const recoveredIds: PanelId[] = [];
  const next: PanelStates = {
    assistant: { ...panels.assistant, bounds: { ...panels.assistant.bounds } },
    terminal: { ...panels.terminal, bounds: { ...panels.terminal.bounds } },
    inspector: { ...panels.inspector, bounds: { ...panels.inspector.bounds } },
  };
  for (const id of DETACHABLE_PANEL_IDS) {
    if (next[id].mode === 'window' && !openSet.has(panelWindowLabel(id))) {
      next[id].mode = 'docked';
      changed = true;
      recoveredIds.push(id);
    }
  }
  return { panels: next, changed, recoveredIds };
}
