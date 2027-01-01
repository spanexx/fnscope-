import { useCallback, useEffect, useRef, useState } from 'react';
import type {
  KeyboardEvent as ReactKeyboardEvent,
  MouseEvent as ReactMouseEvent,
  PointerEvent as ReactPointerEvent,
} from 'react';
import { clampResizableWidth, type ResizableWidthBounds } from './resizableWidth';

/** Persisted drag/keyboard resize state options for a side panel. */
export interface UseResizableWidthOptions extends ResizableWidthBounds {
  defaultWidth: number;
  storageKey: string;
  /** Pixels moved per ArrowLeft/ArrowRight press. */
  keyboardStep?: number;
  /** Which arrow widens the panel; left-hand panels widen on ArrowRight. */
  growKey?: 'left' | 'right';
}

/** Pointer/keyboard handlers spread onto a separator element. */
export interface ResizableWidthHandlers {
  onPointerDown: (event: ReactPointerEvent<HTMLDivElement>) => void;
  onPointerMove: (event: ReactPointerEvent<HTMLDivElement>) => void;
  onPointerUp: (event: ReactPointerEvent<HTMLDivElement>) => void;
  onPointerCancel: (event: ReactPointerEvent<HTMLDivElement>) => void;
  onKeyDown: (event: ReactKeyboardEvent<HTMLDivElement>) => void;
  onDoubleClick: (event: ReactMouseEvent<HTMLDivElement>) => void;
}

function currentViewport(): number | null {
  if (typeof window === 'undefined' || !(window.innerWidth > 0)) return null;
  return window.innerWidth;
}

function readStoredWidth(storageKey: string, fallback: number): number {
  if (typeof window === 'undefined') return fallback;
  try {
    const raw = window.localStorage.getItem(storageKey);
    const parsed = raw ? Number(raw) : Number.NaN;
    return Number.isFinite(parsed) && parsed > 0 ? parsed : fallback;
  } catch {
    return fallback;
  }
}

function persistWidth(storageKey: string, width: number): void {
  if (typeof window === 'undefined') return;
  try {
    window.localStorage.setItem(storageKey, String(Math.round(width)));
  } catch {
    // Storage is a convenience; resizing still works for this session.
  }
}

function clearStoredWidth(storageKey: string): void {
  if (typeof window === 'undefined') return;
  try {
    window.localStorage.removeItem(storageKey);
  } catch {
    // Storage is a convenience; resetting still works for this session.
  }
}

/**
 * Width state for a side panel resized by dragging, arrow keys and
 * double-click reset. Pointer capture keeps the drag alive outside the handle.
 */
export function useResizableWidth({
  defaultWidth,
  min,
  max,
  reserve,
  storageKey,
  keyboardStep = 24,
  growKey = 'right',
}: UseResizableWidthOptions): {
  width: number;
  handlers: ResizableWidthHandlers;
  reset: () => void;
} {
  const bounds: ResizableWidthBounds = { min, max, reserve };
  const [storedWidth, setStoredWidth] = useState(() =>
    readStoredWidth(storageKey, defaultWidth)
  );
  const [viewport, setViewport] = useState<number | null>(currentViewport);
  const dragRef = useRef<{
    pointerId: number;
    startX: number;
    startWidth: number;
    nextWidth: number;
  } | null>(null);
  const width = clampResizableWidth(storedWidth, bounds, viewport);

  useEffect(() => {
    if (typeof window === 'undefined') return undefined;
    const onResize = () => setViewport(currentViewport());
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);

  const onPointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
    event.currentTarget.setPointerCapture?.(event.pointerId);
    dragRef.current = {
      pointerId: event.pointerId,
      startX: event.clientX,
      startWidth: width,
      nextWidth: width,
    };
  };

  const onPointerMove = (event: ReactPointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current;
    if (!drag || drag.pointerId !== event.pointerId) return;
    const next = clampResizableWidth(
      drag.startWidth + (event.clientX - drag.startX),
      bounds,
      currentViewport()
    );
    drag.nextWidth = next;
    setStoredWidth(next);
  };

  const endDrag = (event: ReactPointerEvent<HTMLDivElement>, persist: boolean) => {
    const drag = dragRef.current;
    if (!drag || drag.pointerId !== event.pointerId) return;
    dragRef.current = null;
    if (event.currentTarget.hasPointerCapture?.(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
    if (persist) persistWidth(storageKey, drag.nextWidth);
  };

  const onPointerUp = (event: ReactPointerEvent<HTMLDivElement>) => endDrag(event, true);
  const onPointerCancel = (event: ReactPointerEvent<HTMLDivElement>) => endDrag(event, false);

  const onKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
    event.preventDefault();
    const grows =
      growKey === 'right' ? event.key === 'ArrowRight' : event.key === 'ArrowLeft';
    const next = clampResizableWidth(
      width + (grows ? keyboardStep : -keyboardStep),
      bounds,
      currentViewport()
    );
    setStoredWidth(next);
    persistWidth(storageKey, next);
  };

  const reset = useCallback(() => {
    dragRef.current = null;
    clearStoredWidth(storageKey);
    setStoredWidth(defaultWidth);
  }, [defaultWidth, storageKey]);

  const onDoubleClick = (_event: ReactMouseEvent<HTMLDivElement>) => reset();

  return {
    width,
    reset,
    handlers: {
      onPointerDown,
      onPointerMove,
      onPointerUp,
      onPointerCancel,
      onKeyDown,
      onDoubleClick,
    },
  };
}
