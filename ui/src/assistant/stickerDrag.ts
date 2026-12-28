import React, { useCallback, useRef, useState } from 'react';
import {
  clampStickerOpenRight,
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
  startX: number;
  startY: number;
  startTop: number;
  startRight: number;
  panelOpen: boolean;
  moved: boolean;
}

function readStoredPosition(storageKey: string): StickerPosition {
  try {
    if (typeof window === 'undefined') return { top: null, openRight: null };
    const raw = window.localStorage.getItem(`${STORAGE_PREFIX}${storageKey}`);
    return raw ? normalizeStickerPosition(JSON.parse(raw)) : { top: null, openRight: null };
  } catch {
    return { top: null, openRight: null };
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
 * Shared edge-sticker drag behavior: both stickers move freely while the
 * assistant dock is open, but snap back to the viewport's right edge when it
 * is closed (vertical position remains adjustable in both states).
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
  const currentRight = layout.style?.right ?? 0;

  const onPointerDown = useCallback(
    (event: React.PointerEvent<HTMLButtonElement>) => {
      if (!layout.draggable || event.button !== 0) return;
      const target = event.currentTarget;
      dragRef.current = {
        pointerId: event.pointerId,
        startX: event.clientX,
        startY: event.clientY,
        startTop: currentTop,
        startRight: currentRight,
        panelOpen,
        moved: false,
      };
      target.setPointerCapture?.(event.pointerId);
    },
    [layout.draggable, currentTop, currentRight, panelOpen]
  );

  const onPointerMove = useCallback((event: React.PointerEvent<HTMLButtonElement>) => {
    const drag = dragRef.current;
    if (!drag || drag.pointerId !== event.pointerId) return;
    const dx = event.clientX - drag.startX;
    const dy = event.clientY - drag.startY;
    if ((drag.panelOpen && Math.abs(dx) > 4) || Math.abs(dy) > 4) drag.moved = true;
    const nextTop = clampStickerTop(drag.startTop + dy, window.innerHeight);
    const nextOpenRight =
      drag.panelOpen && Math.abs(dx) > 4
        ? clampStickerOpenRight(drag.startRight - dx, window.innerWidth)
        : positionRef.current.openRight;
    const next = { top: nextTop, openRight: nextOpenRight };
    if (
      positionRef.current.top === next.top &&
      positionRef.current.openRight === next.openRight
    ) {
      return;
    }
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
