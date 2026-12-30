import React, { useEffect, useRef, useState } from 'react';
import { HUD_PANEL_MAX_RESIZE, HUD_PANEL_MIN_RESIZE, clampHudPanelWidth } from './hud';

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
  adjust: (delta: number) => void;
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
    let next = 0;
    let moved = false;
    const move = (moveEvent: PointerEvent) => {
      const wanted = alignRight
        ? startWidth + (startX - moveEvent.clientX)
        : startWidth + (moveEvent.clientX - startX);
      if (Math.abs(moveEvent.clientX - startX) === 0) return;
      next = clampHudPanelWidth(wanted);
      moved = true;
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
      if (!moved) return;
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

  const adjust = (delta: number) => {
    const next = clampHudPanelWidth(width + delta);
    setSavedWidth(next);
    persistWidth(next);
  };

  const reset = () => {
    setResizingWidth(null);
    setSavedWidth(0);
    persistWidth(0);
  };

  return { width, begin, adjust, reset };
}

interface HudWidthHandleProps {
  alignRight: boolean;
  value: number;
  onKeyAdjust: (delta: number) => void;
  onPointerDown: React.PointerEventHandler<HTMLDivElement>;
  onDoubleClick: React.MouseEventHandler<HTMLDivElement>;
}

/** Draggable vertical edge handle; keyboard arrows and double-click reset supported. */
export function HudWidthHandle({
  alignRight,
  value,
  onKeyAdjust,
  onPointerDown,
  onDoubleClick,
}: HudWidthHandleProps) {
  return (
    <div
      role="separator"
      tabIndex={0}
      aria-orientation="vertical"
      aria-label="Resize Live Operator width"
      aria-valuemin={HUD_PANEL_MIN_RESIZE}
      aria-valuemax={HUD_PANEL_MAX_RESIZE}
      aria-valuenow={Math.round(value)}
      title="Drag or use arrow keys to resize width; double-click for automatic width"
      data-live-operator-width-handle
      onPointerDown={onPointerDown}
      onDoubleClick={onDoubleClick}
      onKeyDown={(event) => {
        if (event.key === 'ArrowLeft') {
          event.preventDefault();
          onKeyAdjust(-20);
        } else if (event.key === 'ArrowRight') {
          event.preventDefault();
          onKeyAdjust(20);
        }
      }}
      className={`absolute top-1/2 h-10 w-2 -translate-y-1/2 cursor-ew-resize touch-none rounded-full bg-line-strong/80 opacity-70 transition-colors hover:bg-accent hover:opacity-100 focus-visible:bg-accent focus-visible:opacity-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
        alignRight ? '-left-2' : '-right-2'
      }`}
    />
  );
}
