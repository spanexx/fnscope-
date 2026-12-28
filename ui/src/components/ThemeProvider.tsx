import React, {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useSyncExternalStore,
} from 'react';
import type { ThemeName } from '../types/index';
import {
  getUiState,
  hydrateUiState,
  setUiState,
  subscribeUiState,
} from '../state/uiState';

interface ThemeContextValue {
  theme: ThemeName;
  setTheme: (theme: ThemeName) => void;
  toggleTheme: () => void;
}

const ThemeContext = createContext<ThemeContextValue | null>(null);

/** Owns the Paper/Graphite palette through the shared persisted state. */
export function ThemeProvider({ children }: { children: React.ReactNode }) {
  const theme = useSyncExternalStore(
    subscribeUiState,
    () => getUiState().theme,
    () => getUiState().theme
  );

  // ThemeProvider is the outermost consumer, so it also starts hydration.
  useEffect(() => {
    void hydrateUiState();
  }, []);

  useEffect(() => {
    document.documentElement.setAttribute('data-theme', theme);
  }, [theme]);

  const setTheme = useCallback((next: ThemeName) => setUiState({ theme: next }), []);
  const toggleTheme = useCallback(() => {
    setUiState({ theme: getUiState().theme === 'paper' ? 'graphite' : 'paper' });
  }, []);

  const value = useMemo(() => ({ theme, setTheme, toggleTheme }), [theme, setTheme, toggleTheme]);
  return <ThemeContext.Provider value={value}>{children}</ThemeContext.Provider>;
}

export function useTheme(): ThemeContextValue {
  const context = useContext(ThemeContext);
  if (!context) throw new Error('useTheme must be used inside ThemeProvider');
  return context;
}
