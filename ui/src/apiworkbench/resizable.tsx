import React, { useEffect, useRef, useState } from 'react';

const LEFT_KEY = 'fnscope.api.columns.left';
const RIGHT_KEY = 'fnscope.api.columns.right';
const MIN_CENTER = 420;

interface Options {
  leftDefault?: number;
  rightDefault?: number;
  leftMin?: number;
  leftMax?: number;
  rightMin?: number;
  rightMax?: number;
}

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

function loadWidth(key: string, fallback: number, min: number, max: number): number {
  try {
    const raw = window.localStorage.getItem(key);
    const value = raw ? Number(raw) : NaN;
    return Number.isFinite(value) ? clamp(value, min, max) : fallback;
  } catch {
    return fallback;
  }
}

export interface ResizableColumns {
  left: number;
  right: number;
  dragging: 'left' | 'right' | null;
  startLeft: (event: React.PointerEvent<HTMLElement>) => void;
  startRight: (event: React.PointerEvent<HTMLElement>) => void;
  resetLeft: () => void;
  resetRight: () => void;
}

/** Drag-resizable sidebar widths persisted to localStorage; center always keeps a minimum. */
export function useResizableColumns({
  leftDefault = 256, rightDefault = 380,
  leftMin = 200, leftMax = 460,
  rightMin = 300, rightMax = 640,
}: Options = {}): ResizableColumns {
  const [left, setLeft] = useState(() => loadWidth(LEFT_KEY, leftDefault, leftMin, leftMax));
  const [right, setRight] = useState(() => loadWidth(RIGHT_KEY, rightDefault, rightMin, rightMax));
  const [dragging, setDragging] = useState<'left' | 'right' | null>(null);
  const latest = useRef({ left, right });
  latest.current = { left, right };

  useEffect(() => {
    try { window.localStorage.setItem(LEFT_KEY, String(left)); } catch { /* storage disabled */ }
  }, [left]);
  useEffect(() => {
    try { window.localStorage.setItem(RIGHT_KEY, String(right)); } catch { /* storage disabled */ }
  }, [right]);

  const begin = (side: 'left' | 'right', event: React.PointerEvent<HTMLElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
    const startX = event.clientX;
    const start = side === 'left' ? latest.current.left : latest.current.right;
    const previousCursor = document.body.style.cursor;
    const previousSelect = document.body.style.userSelect;
    document.body.style.cursor = 'col-resize';
    document.body.style.userSelect = 'none';
    setDragging(side);

    const onMove = (moveEvent: PointerEvent) => {
      const viewport = window.innerWidth;
      if (side === 'left') {
        const maxByCenter = Math.max(leftMin, viewport - latest.current.right - MIN_CENTER);
        setLeft(clamp(start + (moveEvent.clientX - startX), leftMin, Math.min(leftMax, maxByCenter)));
      } else {
        const maxByCenter = Math.max(rightMin, viewport - latest.current.left - MIN_CENTER);
        setRight(clamp(start - (moveEvent.clientX - startX), rightMin, Math.min(rightMax, maxByCenter)));
      }
    };
    const onUp = () => {
      setDragging(null);
      document.body.style.cursor = previousCursor;
      document.body.style.userSelect = previousSelect;
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
      window.removeEventListener('pointercancel', onUp);
    };
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
    window.addEventListener('pointercancel', onUp);
  };

  return {
    left,
    right,
    dragging,
    startLeft: (event) => begin('left', event),
    startRight: (event) => begin('right', event),
    resetLeft: () => setLeft(leftDefault),
    resetRight: () => setRight(rightDefault),
  };
}

interface HandleProps {
  side: 'left' | 'right';
  active?: boolean;
  onPointerDown: (event: React.PointerEvent<HTMLElement>) => void;
  onDoubleClick: () => void;
}

/** Thin vertical grip sitting on a sidebar border; drag to resize, double-click to reset. */
export function ResizeHandle({ side, active, onPointerDown, onDoubleClick }: HandleProps) {
  return (
    <div
      role="separator"
      aria-orientation="vertical"
      aria-label={side === 'left' ? 'Resize left sidebar' : 'Resize right sidebar'}
      title="Drag to resize · double-click to reset"
      onPointerDown={onPointerDown}
      onDoubleClick={onDoubleClick}
      data-resize-handle={side}
      className={`api-resize-handle absolute inset-y-0 z-20 w-[7px] cursor-col-resize touch-none ${side === 'left' ? '-right-[4px]' : '-left-[4px]'} ${active ? 'active' : ''}`}
    />
  );
}
