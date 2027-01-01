import React from 'react';
import { createPortal } from 'react-dom';
import { Waypoints } from 'lucide-react';
import { ThemeProvider } from '../components/ThemeProvider';
import { ToastProvider } from '../components/Toast';
import WebviewGuard from '../components/WebviewGuard';
import { closePanelWindow, createPanelWindow, focusPanelWindow, isDesktopShell, listPanelWindows } from '../platform/desktop';
import { API_WORKSPACE_LABEL } from '../state/panelRecovery';
import { API_WORKSPACE_TOGGLE_EVENT } from '../state/shortcutEvents';
import { API_WORKSPACE_SHORTCUT, shortcutLabel, shortcutTitle } from '../state/shortcuts';
import { noteDetachedWindowOpened, useDetachedWindowSync } from '../state/useDetachedWindows';
import ApiWorkbench from './ApiWorkbench';
import { ApiWorkspaceAssistant } from './workspaceAssistant';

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
    noteDetachedWindowOpened(API_WORKSPACE_LABEL);
    return true;
  }
  const url = new URL(`${window.location.origin}/`);
  url.searchParams.set('workspace', 'api');
  url.searchParams.set('scope', scope.id);
  url.searchParams.set('label', scope.label);
  const opened = await createPanelWindow(
    API_WORKSPACE_LABEL,
    url.toString(),
    `fnscope \u00b7 API workspace \u00b7 ${scope.label}`,
    { width: 1280, height: 860, minWidth: 900, minHeight: 600 }
  );
  if (opened) noteDetachedWindowOpened(API_WORKSPACE_LABEL);
  return opened;
}

/** Owns the main-window API workspace open action plus overlay fallback node. */
export function useApiWorkspace(scope: { id: string; label: string } | null): {
  open: () => void;
  overlay: React.ReactNode;
  overlayOpen: boolean;
} {
  const [overlayOpen, setOverlayOpen] = React.useState(false);
  const open = React.useCallback(() => {
    if (!scope) return;
    void openApiWorkspaceWindow(scope).then((opened) => {
      if (!opened) setOverlayOpen(true);
    });
  }, [scope?.id, scope?.label]);
  const overlay =
    overlayOpen && scope ? (
      <ApiWorkbench
        scopeId={scope.id}
        scopeLabel={scope.label}
        onClose={() => setOverlayOpen(false)}
      />
    ) : null;
  return { open, overlay, overlayOpen };
}

/** Far-right status-bar trigger plus browser-lane overlay portal fallback. */
export function ApiWorkspaceControl({ scope }: { scope: { id: string; label: string } | null }) {
  const { open, overlay, overlayOpen } = useApiWorkspace(scope);
  React.useEffect(() => {
    const onToggle = () => open();
    window.addEventListener(API_WORKSPACE_TOGGLE_EVENT, onToggle);
    return () => window.removeEventListener(API_WORKSPACE_TOGGLE_EVENT, onToggle);
  }, [open]);
  return (
    <>
      <button
        type="button"
        data-api-workbench-trigger
        aria-label={`API workspace (${shortcutLabel(API_WORKSPACE_SHORTCUT)})`}
        aria-pressed={overlayOpen}
        disabled={!scope}
        onClick={open}
        title={
          !scope
            ? 'Open a project first'
            : shortcutTitle(
                overlayOpen
                  ? 'API workspace is open'
                  : 'Open the API workspace: endpoints, scenarios and load simulation',
                API_WORKSPACE_SHORTCUT
              )
        }
        className="ml-auto inline-flex h-[22px] shrink-0 items-center gap-1 rounded border border-accent/40 bg-accent/10 px-1.5 text-[10.5px] font-medium text-accent transition-colors hover:border-accent/60 hover:bg-accent/15 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40"
      >
        <Waypoints className="h-3 w-3" aria-hidden="true" />
        API workspace
      </button>
      {overlay && typeof document !== 'undefined' ? createPortal(overlay, document.body) : null}
    </>
  );
}

/** Standalone window shell for the detached API workbench. */
export function ApiWorkspaceWindow({ workspace }: { workspace: ApiWorkspaceTarget }) {
  useDetachedWindowSync();
  return (
    <ThemeProvider>
      <ToastProvider>
        <WebviewGuard />
        <ApiWorkspaceAssistant workspace={workspace}>
          <ApiWorkbench
            scopeId={workspace.scopeId}
            scopeLabel={workspace.scopeLabel}
            onClose={() => void closePanelWindow()}
          />
        </ApiWorkspaceAssistant>
      </ToastProvider>
    </ThemeProvider>
  );
}
