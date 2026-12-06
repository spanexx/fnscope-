import React, { createContext, useContext } from 'react';

export interface AssistantMention {
  /** Monotonic request id so repeated mentions of the same object still fire. */
  seq: number;
  /** Stable object id, used to avoid duplicate chips. */
  id: string;
  /** Short chip such as "Step 1" or "Input ctx". */
  label: string;
  /** A compact fact the model should use, e.g. the step title. */
  detail: string;
}

export interface AssistantActions {
  /** Add one UI object to the assistant context without writing a question. */
  mention: (id: string, label: string, detail: string) => void;
  /** Show the dock without changing its context. */
  openAssistant: () => void;
}

const AssistantActionsContext = createContext<AssistantActions | null>(null);

/** Provides the workspace-wide mention actions to deeply nested panels. */
export function AssistantActionsProvider({
  value,
  children,
}: {
  value: AssistantActions;
  children: React.ReactNode;
}) {
  return (
    <AssistantActionsContext.Provider value={value}>{children}</AssistantActionsContext.Provider>
  );
}

/** Returns the global mention actions, or null outside the workspace shell. */
export function useAssistantActions(): AssistantActions | null {
  return useContext(AssistantActionsContext);
}
