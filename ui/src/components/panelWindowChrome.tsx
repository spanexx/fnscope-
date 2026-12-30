import React, { createContext, useContext } from 'react';

/** True only inside the floating DetachablePanel frame that owns window controls. */
const FloatingPanelFrameContext = createContext(false);

/** Supplies floating-frame ownership so descendant toolbars hide duplicate chrome. */
export function FloatingPanelFrameProvider({ children }: { children: React.ReactNode }) {
  return (
    <FloatingPanelFrameContext.Provider value={true}>{children}</FloatingPanelFrameContext.Provider>
  );
}

/** True when the outer floating frame already renders minimize, maximize and close. */
export function useFloatingPanelFrame(): boolean {
  return useContext(FloatingPanelFrameContext);
}
