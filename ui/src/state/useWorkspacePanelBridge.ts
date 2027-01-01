import { useCallback, useMemo } from 'react';
import type { Dispatch, SetStateAction } from 'react';
import type { FnRecord, ViewId } from '../types/index';
import type { EditorReveal } from '../files/editorReveal';
import type { HudPoint } from '../assistant/hud';
import { getUiState, setUiState } from './uiState';
import type { PanelId } from './uiState';
import type { WorkspaceSnapshot } from './panelSync';
import { useWorkspaceSync } from './useWorkspaceSync';

interface WorkspacePanelBridgeOptions {
  panelWindow: PanelId | null;
  scopeId: string | null;
  selectedId: string | null;
  draftSelectedIds: string[];
  schemaSelectedIds: string[];
  view: ViewId;
  theme: string;
  openFile: string | null;
  reveal: EditorReveal | null;
  liveOperatorEnabled: boolean;
  liveOperatorPos: HudPoint | null;
  scopeIdRef: { current: string | null };
  selectedIdRef: { current: string | null };
  graphIndexRef: { current: Map<string, FnRecord> | null };
  onScopeId: (id: string) => void;
  onView: (view: ViewId) => void;
  onTheme: (theme: 'paper' | 'graphite') => void;
  onSelected: (id: string | null, fn: FnRecord | null) => void;
  setDraftSelectedIds: Dispatch<SetStateAction<string[]>>;
  setSchemaSelectedIds: Dispatch<SetStateAction<string[]>>;
  setSchemaSelectedId: Dispatch<SetStateAction<string | null>>;
  onOpenRemoteFile: (path: string, reveal: EditorReveal | null) => void;
  onPanelClosed: (panel: string) => void;
}

function sameList(a: string[], b: string[]): boolean {
  return a.length === b.length && a.every((value, index) => value === b[index]);
}

/**
 * Wires App's workspace state into the two-way panel bridge. Incoming remote
 * selections and files are applied without echoing unchanged React state, so
 * a detached editor stays in lockstep with the main window.
 */
export function useWorkspacePanelBridge({
  panelWindow,
  scopeId,
  selectedId,
  draftSelectedIds,
  schemaSelectedIds,
  view,
  theme,
  openFile,
  reveal,
  liveOperatorEnabled,
  liveOperatorPos,
  scopeIdRef,
  selectedIdRef,
  graphIndexRef,
  onScopeId,
  onView,
  onTheme,
  onSelected,
  setDraftSelectedIds,
  setSchemaSelectedIds,
  setSchemaSelectedId,
  onOpenRemoteFile,
  onPanelClosed,
}: WorkspacePanelBridgeOptions): void {
  const apply = useCallback(
    (state: WorkspaceSnapshot) => {
      if (state.scopeId && state.scopeId !== scopeIdRef.current) onScopeId(state.scopeId);
      if (state.view) onView(state.view as ViewId);
      if (
        (state.theme === 'paper' || state.theme === 'graphite') &&
        state.theme !== getUiState().theme
      ) {
        onTheme(state.theme);
      }
      if (state.selectedId !== selectedIdRef.current) {
        const fn = state.selectedId
          ? graphIndexRef.current?.get(state.selectedId) ?? null
          : null;
        onSelected(state.selectedId, fn);
      }
      setDraftSelectedIds((current) =>
        sameList(current, state.draftSelectedIds) ? current : state.draftSelectedIds
      );
      setSchemaSelectedIds((current) =>
        sameList(current, state.schemaSelectedIds) ? current : state.schemaSelectedIds
      );
      setSchemaSelectedId((current) => {
        const next = state.schemaSelectedIds[0] ?? null;
        return current === next ? current : next;
      });
      if (state.openFile) onOpenRemoteFile(state.openFile, state.reveal);
      if (state.liveOperatorEnabled !== undefined && state.liveOperatorEnabled !== getUiState().liveOperatorEnabled) {
        setUiState({ liveOperatorEnabled: state.liveOperatorEnabled });
      }
      if (state.liveOperatorPos !== undefined && JSON.stringify(state.liveOperatorPos) !== JSON.stringify(getUiState().liveOperatorPos)) {
        setUiState({ liveOperatorPos: state.liveOperatorPos });
      }
    },
    [
      scopeIdRef,
      selectedIdRef,
      graphIndexRef,
      onScopeId,
      onView,
      onTheme,
      onSelected,
      setDraftSelectedIds,
      setSchemaSelectedIds,
      setSchemaSelectedId,
      onOpenRemoteFile,
    ]
  );
  const workspaceState = useMemo(
    () => ({
      scopeId,
      selectedId,
      draftSelectedIds,
      schemaSelectedIds,
      view,
      theme,
      openFile,
      reveal,
      liveOperatorEnabled,
      liveOperatorPos,
    }),
    [scopeId, selectedId, draftSelectedIds, schemaSelectedIds, view, theme, openFile, reveal, liveOperatorEnabled, liveOperatorPos]
  );
  useWorkspaceSync({
    panelWindow,
    workspaceState,
    onApply: apply,
    onPanelClosed,
  });
}
