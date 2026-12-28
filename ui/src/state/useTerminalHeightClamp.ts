import { useEffect } from 'react';
import { clampTerminalHeight, getUiState, setUiState } from './uiState';

/** Re-clamps the terminal height to the live viewport after a window resize. */
export function useTerminalHeightClamp(): void {
  useEffect(() => {
    const onResize = () => {
      const available = window.innerHeight - 46 - 26 - 32;
      const next = clampTerminalHeight(Math.min(getUiState().terminalHeight, available));
      if (next !== getUiState().terminalHeight) setUiState({ terminalHeight: next });
    };
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);
}
