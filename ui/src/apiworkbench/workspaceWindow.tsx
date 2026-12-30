import React from 'react';
import { ThemeProvider } from '../components/ThemeProvider';
import { ToastProvider } from '../components/Toast';
import { closePanelWindow, createPanelWindow, focusPanelWindow, isDesktopShell, listPanelWindows } from '../platform/desktop';
import { API_WORKSPACE_LABEL } from '../state/panelRecovery';
import ApiWorkbench from './ApiWorkbench';

/** Detached API workspace scope descriptor parsed from the pop-out URL. */
export interface ApiWorkspaceTarget {
  scopeId: string;
  scopeLabel: string;
}

/**
 * Opens or focuses the detached API workspace window on desktop. Returns false
 * in the browser lane (or when native creation fails) so the caller can keep
 * the full-screen overlay fallback.
 */
export async function openApiWorkspaceWindow(scope: {
  id: string;
  label: string;
}): Promise<boolean> {
  if (!isDesktopShell()) return false;
  const openLabels = await listPanelWindows();
  if (openLabels.includes(API_WORKSPACE_LABEL) && (await focusPanelWindow(API_WORKSPACE_LABEL))) {
    return true;
  }
  const url = new URL(`${window.location.origin}/`);
  url.searchParams.set('workspace', 'api');
  url.searchParams.set('scope', scope.id);
  url.searchParams.set('label', scope.label);
  return createPanelWindow(
    API_WORKSPACE_LABEL,
    url.toString(),
    `fnscope \u00b7 API workspace \u00b7 ${scope.label}`,
    { width: 1280, height: 860, minWidth: 900, minHeight: 600 }
  );
}

/** Standalone window shell for the detached API workbench. */
export function ApiWorkspaceWindow({ workspace }: { workspace: ApiWorkspaceTarget }) {
  return (
    <ThemeProvider>
      <ToastProvider>
        <ApiWorkbench
          scopeId={workspace.scopeId}
          scopeLabel={workspace.scopeLabel}
          onClose={() => void closePanelWindow()}
        />
      </ToastProvider>
    </ThemeProvider>
  );
}
