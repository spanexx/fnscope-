import React, { useEffect, useRef, useState } from 'react';

const STORAGE_KEY = 'fnscope-source-control-width';
const MIN_WIDTH = 720;

function widthBounds(): { floor: number; ceiling: number } {
  const inner = typeof window === 'undefined' ? 1440 : window.innerWidth;
  // Leave a sliver of backdrop at the ceiling so the overlay never fully disappears.
  const ceiling = Math.max(1, Math.min(inner, Math.round(inner * 0.98)));
  return { floor: Math.min(MIN_WIDTH, ceiling), ceiling };
}

function clampWidth(value: number): number {
  const { floor, ceiling } = widthBounds();
  return Math.round(Math.min(ceiling, Math.max(floor, value)));
}

function readWidth(): number | null {
  if (typeof window === 'undefined') return null;
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    const parsed = raw ? Number(raw) : NaN;
    return Number.isFinite(parsed) && parsed >= MIN_WIDTH ? clampWidth(parsed) : null;
  } catch {
    return null;
  }
}

function saveWidth(value: number) {
  try {
    window.localStorage.setItem(STORAGE_KEY, String(Math.round(value)));
  } catch {
    // Storage can be unavailable in private/embedded contexts; resizing still works.
  }
}

/** Pointer/keyboard width resize for the Source Control overlay; drag left to expand. */
export function useDrawerResize() {
  const [width, setWidth] = useState<number | null>(readWidth);
  const drag = useRef<{ startX: number; startWidth: number } | null>(null);
  const latest = useRef<number | null>(null);

  useEffect(() => {
    const onMove = (event: PointerEvent) => {
      if (!drag.current) return;
      const next = clampWidth(drag.current.startWidth + (drag.current.startX - event.clientX));
      latest.current = next;
      setWidth(next);
    };
    const onUp = () => {
      if (!drag.current) return;
      drag.current = null;
      if (latest.current !== null) saveWidth(latest.current);
    };
    const onResize = () => {
      setWidth((current) => {
        if (current === null) return null;
        const next = clampWidth(current);
        if (next !== current) saveWidth(next);
        return next;
      });
    };
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
    window.addEventListener('pointercancel', onUp);
    window.addEventListener('resize', onResize);
    return () => {
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
      window.removeEventListener('pointercancel', onUp);
      window.removeEventListener('resize', onResize);
    };
  }, []);

  const onResizePointerDown = (event: React.PointerEvent<HTMLElement>) => {
    event.preventDefault();
    event.stopPropagation();
    const panel = event.currentTarget.parentElement;
    const startWidth = width ?? panel?.getBoundingClientRect().width ?? 900;
    drag.current = { startX: event.clientX, startWidth };
    latest.current = startWidth;
    event.currentTarget.setPointerCapture?.(event.pointerId);
  };

  const onResizeKeyDown = (event: React.KeyboardEvent<HTMLElement>) => {
    if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
    event.preventDefault();
    const current = width ?? event.currentTarget.parentElement?.getBoundingClientRect().width ?? 900;
    const next = clampWidth(current + (event.key === 'ArrowLeft' ? 32 : -32));
    setWidth(next);
    saveWidth(next);
  };

  return { width, onResizePointerDown, onResizeKeyDown };
}
