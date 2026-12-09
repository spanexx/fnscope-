import React, { createContext, useContext } from 'react';
import type { ActionBus } from './bus';
import type { ActiveContextHeader } from './contextHeader';

/** Bus plus the current surface header; the panel needs both on every turn. */
export interface ActionBusValue {
  bus: ActionBus;
  contextHeader: ActiveContextHeader;
}

const ActionBusContext = createContext<ActionBusValue | null>(null);

/** Makes the dispatcher available to the assistant without prop drilling. */
export function ActionBusProvider({
  value,
  children,
}: {
  value: ActionBusValue;
  children: React.ReactNode;
}) {
  return <ActionBusContext.Provider value={value}>{children}</ActionBusContext.Provider>;
}

/** Returns null outside the shell, so a standalone panel never crashes. */
export function useActionBus(): ActionBusValue | null {
  return useContext(ActionBusContext);
}
