import { useEffect } from 'react';
import { focusPanelWindow } from '../platform/desktop';
import { currentDetachedWindowId } from '../state/detachedWindows';
import {
  API_WORKSPACE_TOGGLE_EVENT,
  LIVE_OPERATOR_TOGGLE_EVENT,
  SOURCE_CONTROL_TOGGLE_EVENT,
  THEME_TOGGLE_EVENT,
  WORKSPACE_OPEN_EVENT,
  dispatchShortcutEvent,
} from '../state/shortcutEvents';
import { globalShortcutForEvent, shouldIgnoreGlobalShortcut } from '../state/shortcuts';
import { detachedWindowById, refreshDetachedWindows } from '../state/useDetachedWindows';

/**
 * One capture-phase key listener mounted inside ThemeProvider so main, panel
 * and API workspace windows all honor the same global shortcut catalog. Capture
 * plus stopImmediatePropagation keeps browser-chrome guards from swallowing
 * Cmd/Ctrl+Shift+P/T after this handler claims the chord.
 */
export default function GlobalShortcutHost() {
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (shouldIgnoreGlobalShortcut(event)) return;
      const action = globalShortcutForEvent(event);
      if (!action) return;
      event.preventDefault();
      event.stopImmediatePropagation();
      switch (action.type) {
        case 'source-control':
          dispatchShortcutEvent(SOURCE_CONTROL_TOGGLE_EVENT);
          return;
        case 'live-operator':
          dispatchShortcutEvent(LIVE_OPERATOR_TOGGLE_EVENT);
          return;
        case 'api-workspace':
          dispatchShortcutEvent(API_WORKSPACE_TOGGLE_EVENT);
          return;
        case 'workspace':
          dispatchShortcutEvent(WORKSPACE_OPEN_EVENT);
          return;
        case 'theme':
          dispatchShortcutEvent(THEME_TOGGLE_EVENT);
          return;
        case 'focus-window': {
          const descriptor = detachedWindowById(action.windowId);
          if (!descriptor || currentDetachedWindowId() === descriptor.id) return;
          void focusPanelWindow(descriptor.label).then((focused) => {
            if (!focused) void refreshDetachedWindows();
          });
          return;
        }
      }
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, []);
  return null;
}
