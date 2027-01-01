import React from 'react';
import { focusPanelWindow } from '../platform/desktop';
import { shortcutLabel, shortcutTitle } from '../state/shortcuts';
import { useDetachedWindows } from '../state/useDetachedWindows';

/**
 * Compact route tabs in the main status bar for every open detached window.
 * Mirrors the detached-window switcher so both directions stay navigable.
 */
export default function MainWindowRouteTabs() {
  const { switcher } = useDetachedWindows(null);
  if (!switcher.length) return null;
  return (
    <span data-main-window-routes className="inline-flex min-w-0 shrink items-center gap-1 overflow-x-auto">
      {switcher.map((route) => (
        <button
          key={route.id}
          type="button"
          data-main-window-route={route.id}
          data-window-label={route.label}
          title={shortcutTitle(`Focus ${route.title}`, route.shortcut)}
          aria-label={shortcutTitle(`Focus ${route.title}`, route.shortcut)}
          onClick={() => void focusPanelWindow(route.label)}
          className="ws-detached-window-tab"
        >
          <span>{route.title}</span>
          <kbd>{shortcutLabel(route.shortcut)}</kbd>
        </button>
      ))}
    </span>
  );
}
