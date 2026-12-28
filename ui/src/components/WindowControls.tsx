import React, { useEffect, useState } from 'react';
import { Copy, Minus, Square, X } from 'lucide-react';
import { isDesktopShell, windowCommand } from '../platform/desktop';

/**
 * Native window buttons for the frameless desktop shell.
 *
 * The header is the title bar, so the buttons live at its right edge. In the
 * browser lane this renders nothing and the page keeps its own chrome.
 */
export default function WindowControls() {
  const desktop = isDesktopShell();
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    if (!desktop) return;
    let alive = true;
    const sync = () => {
      void windowCommand<boolean>('is_maximized').then((value) => {
        if (alive && value !== null) setMaximized(value);
      });
    };
    sync();
    window.addEventListener('resize', sync);
    return () => {
      alive = false;
      window.removeEventListener('resize', sync);
    };
  }, [desktop]);

  if (!desktop) return null;

  return (
    <div className="ws-window-controls" role="group" aria-label="Window controls">
      <button
        type="button"
        className="ws-window-button"
        aria-label="Minimize window"
        title="Minimize"
        onClick={() => void windowCommand('minimize')}
      >
        <Minus className="h-4 w-4" aria-hidden="true" />
      </button>
      <button
        type="button"
        className="ws-window-button"
        aria-label={maximized ? 'Restore window' : 'Maximize window'}
        title={maximized ? 'Restore' : 'Maximize'}
        onClick={() => void windowCommand('toggle_maximize')}
      >
        {maximized ? (
          <Copy className="h-3.5 w-3.5 -scale-x-100" aria-hidden="true" />
        ) : (
          <Square className="h-3.5 w-3.5" aria-hidden="true" />
        )}
      </button>
      <button
        type="button"
        className="ws-window-button ws-window-button-close"
        aria-label="Close window"
        title="Close"
        onClick={() => void windowCommand('close')}
      >
        <X className="h-4 w-4" aria-hidden="true" />
      </button>
    </div>
  );
}
