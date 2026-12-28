import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  clampDraftSize,
  type DraftBlockPosition,
  type DraftLayout,
} from '../../drafts/index';

interface UseDraftBlocksOptions {
  layout: DraftLayout;
  selectedIds: string[];
  zoom: number;
  /** Shared transient offsets owned by the canvas; both layers read the same drag. */
  transient?: { ids: string[]; dx: number; dy: number } | null;
  /** Expand a card to its downstream subtree for Alt-drag. */
  expandSubtree?: (id: string) => string[];
  /** Report a live group drag so the canvas can paint every layer. */
  onGroupDrag?: (ids: string[], dx: number, dy: number) => void;
  /** Commit a group drag once, on pointerup. */
  onGroupDragEnd?: (ids: string[], dx: number, dy: number) => void;
  onMoveDrafts: (positions: Record<string, { x: number; y: number }>) => void;
  onSelectDraft: (draftId: string, additive: boolean) => void;
  onFocusDraft: (draftId: string) => void;
  onResizeDraft: (draftId: string, size: { width: number; height: number }) => void;
  onManualAdjust: () => void;
}

interface CardDrag {
  ids: string[];
  startX: number;
  startY: number;
  dx: number;
  dy: number;
  moved: boolean;
  origin: Record<string, { x: number; y: number }>;
}

interface ResizeDrag {
  id: string;
  pointerId: number;
  startX: number;
  startY: number;
  width: number;
  height: number;
  moved: boolean;
}

const MOVE_THRESHOLD = 3;

/**
 * Owns draft card dragging, window-style resize and the live display positions.
 * Window listeners survive React re-renders; rAF coalesces fast resize gestures.
 */
export default function useDraftBlocks({
  layout,
  selectedIds,
  zoom,
  transient = null,
  expandSubtree,
  onGroupDrag,
  onGroupDragEnd,
  onMoveDrafts,
  onSelectDraft,
  onFocusDraft,
  onResizeDraft,
  onManualAdjust,
}: UseDraftBlocksOptions) {
  const [cardDrag, setCardDrag] = useState<CardDrag | null>(null);
  const [resizeDrag, setResizeDrag] = useState<ResizeDrag | null>(null);
  const resizeRef = useRef<ResizeDrag | null>(null);
  const resizeFrame = useRef<number | null>(null);
  const resizeListeners = useRef<{
    move: (event: PointerEvent) => void;
    end: () => void;
  } | null>(null);

  const display = useMemo(() => {
    const map = new Map(layout.positions);
    if (cardDrag && !onGroupDrag) {
      for (const id of cardDrag.ids) {
        const base = map.get(id);
        if (!base) continue;
        map.set(id, { ...base, x: base.x + cardDrag.dx, y: base.y + cardDrag.dy });
      }
    }
    if (transient) {
      for (const id of transient.ids) {
        const base = map.get(id);
        if (!base) continue;
        map.set(id, { ...base, x: base.x + transient.dx, y: base.y + transient.dy });
      }
    }
    if (resizeDrag) {
      const base = map.get(resizeDrag.id);
      if (base) {
        const size = clampDraftSize(resizeDrag.width, resizeDrag.height);
        map.set(resizeDrag.id, { ...base, width: size.width, height: size.height });
      }
    }
    return map;
  }, [layout.positions, cardDrag, resizeDrag, transient, onGroupDrag]);

  useEffect(
    () => () => {
      if (resizeFrame.current !== null) window.cancelAnimationFrame(resizeFrame.current);
      const listeners = resizeListeners.current;
      if (listeners) {
        window.removeEventListener('pointermove', listeners.move);
        window.removeEventListener('pointerup', listeners.end);
        window.removeEventListener('pointercancel', listeners.end);
      }
    },
    []
  );

  // Card move: below the threshold the gesture stays a plain select click.
  useEffect(() => {
    if (!cardDrag) return;
    const move = (event: PointerEvent) => {
      const dx = (event.clientX - cardDrag.startX) / zoom;
      const dy = (event.clientY - cardDrag.startY) / zoom;
      const moved = cardDrag.moved || Math.hypot(dx, dy) > MOVE_THRESHOLD;
      if (moved && !cardDrag.moved) {
        onManualAdjust();
        setCardDrag((current) => (current ? { ...current, dx, dy, moved: true } : current));
      }
      if (onGroupDrag) onGroupDrag(cardDrag.ids, dx, dy);
      else setCardDrag((current) => (current ? { ...current, dx, dy, moved } : current));
    };
    const drop = (event: PointerEvent) => {
      const dx = (event.clientX - cardDrag.startX) / zoom;
      const dy = (event.clientY - cardDrag.startY) / zoom;
      const moved = cardDrag.moved || Math.hypot(dx, dy) > MOVE_THRESHOLD;
      if (moved) {
        if (onGroupDragEnd) {
          onGroupDragEnd(cardDrag.ids, dx, dy);
        } else {
          const positions: Record<string, { x: number; y: number }> = {};
          for (const id of cardDrag.ids) {
            const start = cardDrag.origin[id];
            if (!start) continue;
            positions[id] = {
              x: Math.round(start.x + dx),
              y: Math.round(start.y + dy),
            };
          }
          onMoveDrafts(positions);
        }
      } else {
        onSelectDraft(cardDrag.ids[0], false);
      }
      setCardDrag(null);
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', drop, { once: true });
    return () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', drop);
    };
  }, [
    cardDrag,
    zoom,
    onMoveDrafts,
    onSelectDraft,
    onManualAdjust,
    onGroupDrag,
    onGroupDragEnd,
  ]);

  /** Ends the resize, drops its listeners and persists the final footprint. */
  const commitResize = () => {
    const drag = resizeRef.current;
    const listeners = resizeListeners.current;
    resizeRef.current = null;
    resizeListeners.current = null;
    if (listeners) {
      window.removeEventListener('pointermove', listeners.move);
      window.removeEventListener('pointerup', listeners.end);
      window.removeEventListener('pointercancel', listeners.end);
    }
    if (resizeFrame.current !== null) {
      window.cancelAnimationFrame(resizeFrame.current);
      resizeFrame.current = null;
    }
    setResizeDrag(null);
    if (drag?.moved) onResizeDraft(drag.id, clampDraftSize(drag.width, drag.height));
  };

  const startResize = (draftId: string, event: React.PointerEvent<HTMLElement>) => {
    if (event.button !== 0) return;
    event.stopPropagation();
    event.preventDefault();
    const position = display.get(draftId);
    if (!position) return;
    if (resizeListeners.current) commitResize();
    onManualAdjust();
    const drag: ResizeDrag = {
      id: draftId,
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      width: position.width,
      height: position.height,
      moved: false,
    };
    resizeRef.current = drag;
    setResizeDrag({ ...drag });

    const move = (native: PointerEvent) => {
      if (native.pointerId !== drag.pointerId) return;
      const rawWidth = drag.width + (native.clientX - drag.startX) / zoom;
      const rawHeight = drag.height + (native.clientY - drag.startY) / zoom;
      const size = clampDraftSize(rawWidth, rawHeight);
      if (size.width !== rawWidth) drag.startX = native.clientX;
      if (size.height !== rawHeight) drag.startY = native.clientY;
      drag.width = size.width;
      drag.height = size.height;
      drag.moved = true;
      if (resizeFrame.current === null) {
        resizeFrame.current = window.requestAnimationFrame(() => {
          resizeFrame.current = null;
          if (resizeRef.current === drag) setResizeDrag({ ...drag });
        });
      }
    };
    const end = () => commitResize();
    resizeListeners.current = { move, end };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', end, { once: true });
    window.addEventListener('pointercancel', end, { once: true });
  };

  const startCardDrag = (draftId: string, event: React.PointerEvent) => {
    if (event.shiftKey) {
      onSelectDraft(draftId, true);
      return;
    }
    const subtree =
      event.altKey && expandSubtree ? expandSubtree(draftId) : null;
    const selected = new Set(selectedIds);
    const ids =
      subtree ?? (selected.has(draftId) && selectedIds.length > 1 ? selectedIds : [draftId]);
    if (!subtree && !selected.has(draftId)) onFocusDraft(draftId);
    const start: Record<string, { x: number; y: number }> = {};
    for (const id of ids) {
      const position: DraftBlockPosition | undefined = layout.positions.get(id);
      if (position) start[id] = { x: position.x, y: position.y };
    }
    setCardDrag({
      ids,
      startX: event.clientX,
      startY: event.clientY,
      dx: 0,
      dy: 0,
      moved: false,
      origin: start,
    });
  };

  return { display, resizingId: resizeDrag?.id ?? null, startCardDrag, startResize };
}
