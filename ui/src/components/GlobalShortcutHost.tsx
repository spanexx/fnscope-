import { useEffect } from 'react';
import { focusPanelWindow } from '../platform/desktop';
import { API_WORKSPACE, PANEL_WINDOW } from '../state/panelRecovery';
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
          const current = currentDetachedWindowId();
          if (!descriptor || current === descriptor.id || (descriptor.id === 'main' && !current)) return;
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

  useEffect(() => {
    if (!PANEL_WINDOW && !API_WORKSPACE) return undefined;
    const blockLinkNavigation = (event: MouseEvent) => {
      if (event.defaultPrevented) return;
      const target = event.target as Element | null;
      const anchor = target?.closest?.('a[href]') as HTMLAnchorElement | null;
      if (!anchor) return;
      const href = anchor.getAttribute('href') ?? '';
      if (href.startsWith('#')) return;
      // Route links inside detached documents must not navigate or reload the
      // webview away from its panel/API route, even when href is empty/relative.
      event.preventDefault();
      event.stopPropagation();
    };
    window.addEventListener('click', blockLinkNavigation, true);
    window.addEventListener('auxclick', blockLinkNavigation, true);
    return () => {
      window.removeEventListener('click', blockLinkNavigation, true);
      window.removeEventListener('auxclick', blockLinkNavigation, true);
    };
  }, []);

  return null;
}
