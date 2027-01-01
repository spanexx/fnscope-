/** Window-event names used by global shortcuts and menu items to reach actions. */

export const SOURCE_CONTROL_TOGGLE_EVENT = 'fnscope:toggle-source-control';
export const LIVE_OPERATOR_TOGGLE_EVENT = 'fnscope:toggle-live-operator';
export const API_WORKSPACE_TOGGLE_EVENT = 'fnscope:toggle-api-workspace';
export const WORKSPACE_OPEN_EVENT = 'fnscope:open-annotations';
export const THEME_TOGGLE_EVENT = 'fnscope:toggle-theme';

/** Dispatches one shortcut action event; no-op in non-DOM test lanes. */
export function dispatchShortcutEvent(name: string): void {
  if (typeof window === 'undefined') return;
  window.dispatchEvent(new CustomEvent(name));
}
