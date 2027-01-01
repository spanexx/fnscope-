import { useCallback, useEffect, useMemo, useRef } from 'react';
import {
  nextWorkspaceStamp,
  openWorkspaceSync,
  shouldAcceptWorkspaceStamp,
  type WorkspaceMessage,
  type WorkspaceSnapshot,
} from './panelSync';
import type { PanelId } from './uiState';

type UnstampedWorkspaceState = Omit<WorkspaceSnapshot, 'stamp'>;

interface UseWorkspaceSyncOptions {
  panelWindow: PanelId | null;
  workspaceState: UnstampedWorkspaceState;
  /** Applies one accepted remote snapshot; must no-op when the values match. */
  onApply: (state: WorkspaceSnapshot) => void;
  /** Docks a panel whose native window reported closure (main window only). */
  onPanelClosed: (panel: string) => void;
}

/**
 * Owns the BroadcastChannel bridge for the main window and every pop-out.
 * Stamped snapshots flow both ways; stale echoes are dropped before they can
 * roll back a newer selection or open-file target.
 */
export function useWorkspaceSync({
  panelWindow,
  workspaceState,
  onApply,
  onPanelClosed,
}: UseWorkspaceSyncOptions): void {
  const syncRef = useRef<ReturnType<typeof openWorkspaceSync> | null>(null);
  const stampRef = useRef(0);
  /** Pop-outs wait for the main window's welcome state before broadcasting. */
  const syncedRef = useRef(!panelWindow);
  const onApplyRef = useRef(onApply);
  onApplyRef.current = onApply;
  const onPanelClosedRef = useRef(onPanelClosed);
  onPanelClosedRef.current = onPanelClosed;

  const snapshot = useMemo<WorkspaceSnapshot>(() => {
    const stamp = nextWorkspaceStamp(stampRef.current);
    stampRef.current = stamp;
    return { ...workspaceState, stamp };
  }, [workspaceState]);
  const stateRef = useRef(snapshot);
  stateRef.current = snapshot;

  const onMessage = useCallback(
    (message: WorkspaceMessage) => {
      if (message.type === 'hello') {
        syncRef.current?.post({ type: 'state', state: stateRef.current, reply: true });
        return;
      }
      if (message.type === 'panel-closed') {
        onPanelClosedRef.current(message.panel);
        return;
      }
      if (message.type === 'detached-windows') return;
      if (message.type === 'open-session') {
        if (panelWindow === 'assistant') {
          window.dispatchEvent(
            new CustomEvent('fnscope:open-session', {
              detail: { sessionId: message.sessionId },
            })
          );
        }
        return;
      }
      if (message.type === 'quote-range') {
        window.dispatchEvent(
          new CustomEvent('fnscope:quote-range', { detail: message.range })
        );
        return;
      }
      if (message.type === 'file-renamed') {
        window.dispatchEvent(
          new CustomEvent('fnscope:file-renamed', {
            detail: { from: message.from, to: message.to },
          })
        );
        return;
      }
      if (message.type === 'file-removed') {
        window.dispatchEvent(
          new CustomEvent('fnscope:file-removed', { detail: { path: message.path } })
        );
        return;
      }
      const welcome = !syncedRef.current || message.reply === true;
      if (
        !welcome &&
        !shouldAcceptWorkspaceStamp(stampRef.current, message.state.stamp)
      ) {
        return;
      }
      syncedRef.current = true;
      stampRef.current = Math.max(stampRef.current, message.state.stamp);
      onApplyRef.current(message.state);
    },
    [panelWindow]
  );

  useEffect(() => {
    const sync = openWorkspaceSync(onMessage);
    syncRef.current = sync;
    sync.post({ type: 'hello' });
    return () => {
      sync.close();
      syncRef.current = null;
    };
  }, [onMessage]);

  useEffect(() => {
    if (!syncedRef.current) return;
    syncRef.current?.post({ type: 'state', state: snapshot });
  }, [snapshot]);

  useEffect(() => {
    if (!panelWindow) return undefined;
    const sendClose = () =>
      syncRef.current?.post({ type: 'panel-closed', panel: panelWindow });
    window.addEventListener('beforeunload', sendClose);
    return () => window.removeEventListener('beforeunload', sendClose);
  }, [panelWindow]);
}
