import React from 'react';
import { Shield } from 'lucide-react';
import { focusPanelWindow } from '../platform/desktop';
import {
  detachedWindowTitle,
  type DetachedWindowDescriptor,
  type DetachedWindowId,
} from '../state/detachedWindows';
import { shortcutLabel, shortcutTitle } from '../state/shortcuts';
import { refreshDetachedWindows, useDetachedWindows } from '../state/useDetachedWindows';

interface DetachedWindowStatusBarProps {
  /** Current detached window; null for the browser overlay fallback. */
  currentWindow: DetachedWindowId | null;
  /** Compact workspace identity shown at the left. */
  workspaceLabel?: string | null;
  /** Optional API request status kept in the shared minimal bar. */
  detail?: React.ReactNode;
  /** Title used when the shared bar is rendered outside a detached window. */
  fallbackTitle?: string;
  /** Deterministic label override for static render tests. */
  openLabels?: readonly string[];
}

function focusWindow(descriptor: DetachedWindowDescriptor): void {
  void focusPanelWindow(descriptor.label).then((focused) => {
    if (!focused) void refreshDetachedWindows();
  });
}

/**
 * Minimal shared footer for every detached window: compact identity, optional
 * status detail and switcher tabs for every other open detached window. Main
 * keeps the full ProvenanceStrip instead.
 */
export default function DetachedWindowStatusBar({
  currentWindow,
  workspaceLabel,
  detail,
  fallbackTitle = 'API Workspace',
  openLabels,
}: DetachedWindowStatusBarProps) {
  const { switcher } = useDetachedWindows(currentWindow, openLabels);
  const workspace = (workspaceLabel ?? '').trim() || 'fnscope';
  const title = currentWindow ? detachedWindowTitle(currentWindow) : fallbackTitle;
  return (
    <footer
      className="ws-detached-status"
      aria-label="Detached window status"
      data-detached-status-bar
      data-detached-window={currentWindow ?? 'overlay'}
      data-detached-window-tabs={switcher.length}
    >
      <span className="ws-detached-status-identity">
        <span className="inline-flex shrink-0 items-center gap-1 text-muted">
          <Shield className="h-3 w-3 text-ok" aria-hidden="true" />
          <span className="hidden sm:inline">Local only</span>
        </span>
        <span className="h-3 w-px shrink-0 bg-line" aria-hidden="true" />
        <span className="ws-detached-status-workspace min-w-0 truncate" data-detached-workspace title={workspace}>
          {workspace}
        </span>
        <span className="text-faint" aria-hidden="true">
          {'\u00b7'}
        </span>
        <span className="shrink-0 font-medium text-ink" data-detached-window-title>
          {title}
        </span>
      </span>
      {detail ? (
        <span className="ws-detached-status-detail min-w-0 truncate" data-detached-status-detail>
          {detail}
        </span>
      ) : null}
      {currentWindow ? (
        <nav
          className="ws-detached-status-switcher"
          aria-label="Detached windows"
          data-detached-window-switcher
        >
          {switcher.map((descriptor) => (
            <button
              key={descriptor.id}
              type="button"
              data-detached-window-tab={descriptor.id}
              data-window-label={descriptor.label}
              data-shortcut-keys={descriptor.shortcut}
              title={shortcutTitle(`Focus ${descriptor.title}`, descriptor.shortcut)}
              aria-label={shortcutTitle(`Focus ${descriptor.title}`, descriptor.shortcut)}
              onClick={() => focusWindow(descriptor)}
              className="ws-detached-window-tab"
            >
              <span>{descriptor.title}</span>
              <kbd>{shortcutLabel(descriptor.shortcut)}</kbd>
            </button>
          ))}
        </nav>
      ) : null}
    </footer>
  );
}
