import React from 'react';
import { Moon, Sun } from 'lucide-react';
import { THEME_SHORTCUT, shortcutLabel, shortcutTitle } from '../state/shortcuts';

interface ThemeSwitchProps {
  /** True when the graphite palette is active. */
  checked: boolean;
  onChange: () => void;
  className?: string;
}

/** Pill-shaped Paper/Graphite switch with a sliding thumb and sun/moon ends. */
export default function ThemeSwitch({ checked, onChange, className = '' }: ThemeSwitchProps) {
  const nextPalette = checked ? 'Paper' : 'Graphite';
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={`Dark theme (${shortcutLabel(THEME_SHORTCUT)})`}
      title={shortcutTitle(`Switch to ${nextPalette} palette`, THEME_SHORTCUT)}
      data-theme-switch
      data-checked={checked ? 'true' : 'false'}
      onClick={onChange}
      className={`ws-theme-switch ${className}`.trim()}
    >
      <Sun
        className={`ws-theme-switch-icon h-3 w-3 ${checked ? 'text-faint' : 'text-accent'}`}
        aria-hidden="true"
      />
      <Moon
        className={`ws-theme-switch-icon h-3 w-3 ${checked ? 'text-accent' : 'text-faint'}`}
        aria-hidden="true"
      />
      <span className="ws-theme-switch-thumb" aria-hidden="true" />
    </button>
  );
}
