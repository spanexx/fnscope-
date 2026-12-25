/**
 * Pure recovery rules for detachable panels (`assistant`, `terminal`, `inspector`).
 *
 * A panel left in `window` mode after a crash, shutdown or missed close event
 * has no native window to render into. Reconciling saved modes against the live
 * native window labels restores orphaned panels back to the dock.
 */
import type { PanelId, PanelStates } from '../state/uiState';

/** Stable native window label prefix shared with the Tauri desktop shell. */
export const PANEL_WINDOW_PREFIX = 'fnscope-panel-';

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
