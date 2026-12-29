import React, { useCallback, useRef, useState } from 'react';
import {
  clampStickerTop,
  normalizeStickerPosition,
  stickerPlacementLayout,
  type StickerPosition,
} from './stickerPlacement';

const STORAGE_PREFIX = 'fnscope-sticker-position:';

interface StickerDragInput {
  storageKey: string;
  inline: boolean;
  panelOpen: boolean;
  panelWidth: number;
  defaultTop: number;
  rightClearance?: number;
}

interface DragState {
  pointerId: number;
  startY: number;
  startTop: number;
  moved: boolean;
}

function readStoredPosition(storageKey: string): StickerPosition {
  try {
    if (typeof window === 'undefined') return { top: null };
    const raw = window.localStorage.getItem(`${STORAGE_PREFIX}${storageKey}`);
    return raw ? normalizeStickerPosition(JSON.parse(raw)) : { top: null };
  } catch {
    return { top: null };
  }
}

function writeStoredPosition(storageKey: string, position: StickerPosition) {
  try {
    window.localStorage.setItem(`${STORAGE_PREFIX}${storageKey}`, JSON.stringify(position));
  } catch {
    // Storage can be unavailable in private or embedded frames; drag still works.
  }
}

/**
 * Shared edge-sticker drag behavior: stickers slide vertically along their
 * docked edge. The horizontal side is owned by placement (assistant panel left
 * edge when open, viewport right/drawer clearance when closed), so a sticker
 * can never be dragged loose from the panel.
 */
export function useStickerDrag({
  storageKey,
  inline,
  panelOpen,
  panelWidth,
  defaultTop,
  rightClearance = 0,
}: StickerDragInput) {
  const [position, setPosition] = useState<StickerPosition>(() => readStoredPosition(storageKey));
  const positionRef = useRef(position);
  positionRef.current = position;
  const dragRef = useRef<DragState | null>(null);
  const suppressClickRef = useRef(false);
  const layout = stickerPlacementLayout({
    inline,
    panelOpen,
    panelWidth,
    defaultTop,
    position,
    rightClearance,
  });
  const currentTop = layout.style?.top ?? defaultTop;

  const onPointerDown = useCallback(
    (event: React.PointerEvent<HTMLButtonElement>) => {
      if (!layout.draggable || event.button !== 0) return;
      const target = event.currentTarget;
      dragRef.current = {
        pointerId: event.pointerId,
        startY: event.clientY,
        startTop: currentTop,
        moved: false,
      };
      target.setPointerCapture?.(event.pointerId);
    },
    [layout.draggable, currentTop]
  );

  const onPointerMove = useCallback((event: React.PointerEvent<HTMLButtonElement>) => {
    const drag = dragRef.current;
    if (!drag || drag.pointerId !== event.pointerId) return;
    const dy = event.clientY - drag.startY;
    if (Math.abs(dy) > 4) drag.moved = true;
    const nextTop = clampStickerTop(drag.startTop + dy, window.innerHeight);
    if (positionRef.current.top === nextTop) return;
    const next = { top: nextTop };
    positionRef.current = next;
    setPosition(next);
  }, []);

  const finishDrag = useCallback(
    (event: React.PointerEvent<HTMLButtonElement>, cancelled: boolean) => {
      const drag = dragRef.current;
      if (!drag || drag.pointerId !== event.pointerId) return;
      dragRef.current = null;
      if (event.currentTarget.hasPointerCapture?.(event.pointerId)) {
        event.currentTarget.releasePointerCapture?.(event.pointerId);
      }
      if (!cancelled && drag.moved) {
        suppressClickRef.current = true;
        window.setTimeout(() => {
          suppressClickRef.current = false;
        }, 0);
      }
      writeStoredPosition(storageKey, positionRef.current);
    },
    [storageKey]
  );

  const onPointerUp = useCallback(
    (event: React.PointerEvent<HTMLButtonElement>) => finishDrag(event, false),
    [finishDrag]
  );
  const onPointerCancel = useCallback(
    (event: React.PointerEvent<HTMLButtonElement>) => finishDrag(event, true),
    [finishDrag]
  );
  const onClickCapture = useCallback((event: React.MouseEvent<HTMLButtonElement>) => {
    if (!suppressClickRef.current) return;
    suppressClickRef.current = false;
    event.preventDefault();
    event.stopPropagation();
  }, []);

  return {
    layout,
    dragHandlers: {
      onPointerDown,
      onPointerMove,
      onPointerUp,
      onPointerCancel,
      onClickCapture,
    },
  };
}
