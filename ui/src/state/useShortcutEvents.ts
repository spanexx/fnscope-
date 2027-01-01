import { useEffect } from 'react';
import { openApiWorkspaceWindow } from '../apiworkbench/workspaceWindow';
import type { PanelId } from './uiState';
import {
  API_WORKSPACE_TOGGLE_EVENT,
  LIVE_OPERATOR_TOGGLE_EVENT,
} from './shortcutEvents';

interface ShortcutEventOptions {
  /** Current panel window id; null in the main workspace window. */
  panelWindow: PanelId | null;
  /** Active scope target used when a panel window opens the API workspace. */
  apiScope: { id: string; label: string } | null;
  onToggleLiveOperator: () => void;
}

/**
 * Wires App-owned actions to the global shortcut/menu events. Main owns the
 * API workspace overlay via ApiWorkspaceControl, so only panel windows open the
 * detached API workspace here (avoiding a duplicate create/focus attempt).
 */
export function useShortcutEvents({
  panelWindow,
  apiScope,
  onToggleLiveOperator,
}: ShortcutEventOptions): void {
  useEffect(() => {
    const onLive = () => onToggleLiveOperator();
    window.addEventListener(LIVE_OPERATOR_TOGGLE_EVENT, onLive);
    const apiId = apiScope?.id;
    const apiLabel = apiScope?.label;
    const onApi = () => {
      if (!panelWindow || !apiId || !apiLabel) return;
      void openApiWorkspaceWindow({ id: apiId, label: apiLabel });
    };
    if (panelWindow) window.addEventListener(API_WORKSPACE_TOGGLE_EVENT, onApi);
    return () => {
      window.removeEventListener(LIVE_OPERATOR_TOGGLE_EVENT, onLive);
      if (panelWindow) window.removeEventListener(API_WORKSPACE_TOGGLE_EVENT, onApi);
    };
  }, [panelWindow, apiScope?.id, apiScope?.label, onToggleLiveOperator]);
}
