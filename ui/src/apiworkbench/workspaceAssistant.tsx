import React, { useEffect, useMemo, useState, useSyncExternalStore } from 'react';
import { fetchScopeList } from '../api';
import {
  AssistantActionsProvider,
  AssistantPanel,
  AssistantProvider,
  LiveOperatorHud,
} from '../assistant';
import { getUiState, setUiState, subscribeUiState } from '../state/uiState';
import { resolveApiWorkspaceScope, type ApiWorkspaceScopeTarget } from './workspaceScope';
import type { ScopeDescriptor } from '../types/core';

interface Props {
  workspace: ApiWorkspaceScopeTarget;
  children: React.ReactNode;
}

/**
 * Gives the detached API workspace its own assistant runtime, Live Operator HUD
 * and docked drawer, since it renders outside the main WorkspaceApp providers.
 */
export function ApiWorkspaceAssistant({ workspace, children }: Props) {
  const ui = useSyncExternalStore(subscribeUiState, getUiState, getUiState);
  const [scopes, setScopes] = useState<ScopeDescriptor[] | null>(null);
  const [assistantOpen, setAssistantOpen] = useState(false);

  useEffect(() => {
    const controller = new AbortController();
    fetchScopeList(controller.signal)
      .then((result) => setScopes(result.list.scopes))
      .catch(() => {
        // A safe synthetic scope keeps the assistant mounted when the list fails.
      });
    return () => controller.abort();
  }, [workspace.scopeId]);

  const scope = useMemo(
    () => resolveApiWorkspaceScope(workspace, scopes),
    [workspace, scopes]
  );
  const actions = useMemo(
    () => ({
      mention: () => {},
      openAssistant: () => setAssistantOpen(true),
    }),
    []
  );
  const openAssistant = () => setAssistantOpen(true);

  return (
    <AssistantActionsProvider value={actions}>
      <AssistantProvider
        scope={scope}
        fn={null}
        graph={null}
        autoSpeak={ui.liveOperatorSpeakReplies}
        onAutoSpeakChange={(value) => setUiState({ liveOperatorSpeakReplies: value })}
        onOpenAssistant={openAssistant}
      >
        {children}
        {ui.liveOperatorEnabled && scope ? (
          <LiveOperatorHud
            enabled
            position={ui.liveOperatorPos}
            onPositionChange={(position) => setUiState({ liveOperatorPos: position })}
            onExpand={() => setAssistantOpen(true)}
            drawerOpen={assistantOpen}
          />
        ) : null}
        {assistantOpen && scope ? (
          <aside className="ws-assistant-dock" data-open="true" aria-label="Assistant">
            <AssistantPanel
              open
              onClose={() => setAssistantOpen(false)}
              panelMode="docked"
            />
          </aside>
        ) : null}
      </AssistantProvider>
    </AssistantActionsProvider>
  );
}
