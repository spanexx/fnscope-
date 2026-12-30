import React, { useEffect, useRef, useState } from 'react';
import { clampHudPanelWidth } from './hud';

export const HUD_WIDTH_STORAGE_KEY = 'fnscope.liveOperatorPanelWidth';

function readSavedWidth(): number {
  try {
    const raw = window.localStorage.getItem(HUD_WIDTH_STORAGE_KEY);
    return raw ? clampHudPanelWidth(Number(raw)) : 0;
  } catch {
    return 0;
  }
}

function persistWidth(width: number): void {
  try {
    if (width > 0) window.localStorage.setItem(HUD_WIDTH_STORAGE_KEY, String(width));
    else window.localStorage.removeItem(HUD_WIDTH_STORAGE_KEY);
  } catch {
    // Storage is a convenience; resizing still works for this session.
  }
}

/** Persisted horizontal resize state for the Live Operator panel. */
export function useHudWidthResize(autoWidth: number): {
  width: number;
  begin: (event: React.PointerEvent<HTMLElement>, startWidth: number, alignRight: boolean) => void;
  reset: () => void;
} {
  const [savedWidth, setSavedWidth] = useState(readSavedWidth);
  const [resizingWidth, setResizingWidth] = useState<number | null>(null);
  const cleanupRef = useRef<(() => void) | null>(null);
  useEffect(() => () => cleanupRef.current?.(), []);
  const width = resizingWidth ?? (savedWidth > 0 ? savedWidth : autoWidth);

  const begin = (
    event: React.PointerEvent<HTMLElement>,
    startWidth: number,
    alignRight: boolean
  ) => {
    if (event.button !== 0) return;
    event.preventDefault();
    event.stopPropagation();
    cleanupRef.current?.();
    const startX = event.clientX;
    let next = clampHudPanelWidth(startWidth);
    const move = (moveEvent: PointerEvent) => {
      const wanted = alignRight
        ? startWidth + (startX - moveEvent.clientX)
        : startWidth + (moveEvent.clientX - startX);
      next = clampHudPanelWidth(wanted);
      setResizingWidth(next);
    };
    const cleanup = () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', finish);
      window.removeEventListener('pointercancel', cancel);
      cleanupRef.current = null;
    };
    const finish = () => {
      cleanup();
      setResizingWidth(null);
      setSavedWidth(next);
      persistWidth(next);
    };
    const cancel = () => {
      cleanup();
      setResizingWidth(null);
    };
    cleanupRef.current = cleanup;
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', finish);
    window.addEventListener('pointercancel', cancel);
  };

  const reset = () => {
    setResizingWidth(null);
    setSavedWidth(0);
    persistWidth(0);
  };

  return { width, begin, reset };
}

interface HudWidthHandleProps {
  alignRight: boolean;
  onPointerDown: React.PointerEventHandler<HTMLDivElement>;
  onDoubleClick: React.MouseEventHandler<HTMLDivElement>;
}

/** Draggable vertical edge handle; double-click returns to automatic width. */
export function HudWidthHandle({ alignRight, onPointerDown, onDoubleClick }: HudWidthHandleProps) {
  return (
    <div
      role="separator"
      aria-orientation="vertical"
      aria-label="Resize Live Operator width"
      title="Drag to resize width; double-click for automatic width"
      data-live-operator-width-handle
      onPointerDown={onPointerDown}
      onDoubleClick={onDoubleClick}
      className={`absolute top-1/2 h-10 w-1.5 -translate-y-1/2 cursor-ew-resize touch-none rounded-full bg-line-strong/70 opacity-50 transition-colors hover:bg-accent hover:opacity-100 ${
        alignRight ? '-left-2' : '-right-2'
      }`}
    />
  );
}
