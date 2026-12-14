import React, { useCallback, useEffect, useRef, useState } from 'react';
import { ExternalLink, GripHorizontal, PanelBottom, X } from 'lucide-react';
import {
  clampPanelBounds,
  PANEL_MIN_HEIGHT,
  PANEL_MIN_WIDTH,
  type PanelBounds,
  type PanelId,
  type PanelMode,
} from '../state/uiState';

interface DetachablePanelProps {
  panelId: PanelId;
  title: string;
  mode: PanelMode;
  bounds: PanelBounds;
  open: boolean;
  /** Only the Tauri shell can own a native window. */
  canPopOut: boolean;
  onModeChange: (mode: PanelMode) => void;
  onBoundsChange: (bounds: PanelBounds) => void;
  onPopOut: () => void;
  onClose: () => void;
  children: React.ReactNode;
}

interface DragState {
  mode: 'move' | 'resize';
  startX: number;
  startY: number;
  frame: PanelBounds;
  pointerId: number;
}

/**
 * One panel that can stay in its shell slot, float above the canvas, or pop out
 * into a native window. Floating bounds persist; the frame is clamped to the
 * viewport on drag, resize and window resize.
 */
export default function DetachablePanel({
  panelId,
  title,
  mode,
  bounds,
  open,
  canPopOut,
  onModeChange,
  onBoundsChange,
  onPopOut,
  onClose,
  children,
}: DetachablePanelProps) {
  const [frame, setFrame] = useState<PanelBounds>(() =>
    clampPanelBounds(bounds, window.innerWidth, window.innerHeight)
  );
  const frameRef = useRef(frame);
  const dragRef = useRef<DragState | null>(null);
  const frameRequest = useRef<number | null>(null);
  const listenersRef = useRef<{
    move: (event: PointerEvent) => void;
    end: (event: PointerEvent) => void;
  } | null>(null);

  frameRef.current = frame;

  // Re-clamp when the viewport changes; a panel must never hide off-screen.
  useEffect(() => {
    if (mode !== 'floating') return;
    const onResize = () => {
      const next = clampPanelBounds(frameRef.current, window.innerWidth, window.innerHeight);
      frameRef.current = next;
      setFrame(next);
      onBoundsChange(next);
    };
    onResize();
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, [mode, onBoundsChange]);

  useEffect(() => {
    if (!open || mode !== 'floating') return;
    const next = clampPanelBounds(bounds, window.innerWidth, window.innerHeight);
    frameRef.current = next;
    setFrame(next);
    // Bounds are input, not a render loop: only react to a real external change.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [bounds.x, bounds.y, bounds.width, bounds.height, open, mode]);

  useEffect(
    () => () => {
      if (frameRequest.current !== null) window.cancelAnimationFrame(frameRequest.current);
      const listeners = listenersRef.current;
      if (listeners) {
        window.removeEventListener('pointermove', listeners.move);
        window.removeEventListener('pointerup', listeners.end);
        window.removeEventListener('pointercancel', listeners.end);
      }
    },
    []
  );

  const finish = useCallback(() => {
    const listeners = listenersRef.current;
    listenersRef.current = null;
    if (listeners) {
      window.removeEventListener('pointermove', listeners.move);
      window.removeEventListener('pointerup', listeners.end);
      window.removeEventListener('pointercancel', listeners.end);
    }
    if (frameRequest.current !== null) {
      window.cancelAnimationFrame(frameRequest.current);
      frameRequest.current = null;
    }
    dragRef.current = null;
    onBoundsChange(frameRef.current);
  }, [onBoundsChange]);

  const begin = (kind: 'move' | 'resize', event: React.PointerEvent) => {
    if (event.button !== 0) return;
    event.preventDefault();
    event.stopPropagation();
    if (listenersRef.current) finish();
    dragRef.current = {
      mode: kind,
      startX: event.clientX,
      startY: event.clientY,
      frame: frameRef.current,
      pointerId: event.pointerId,
    };

    const move = (native: PointerEvent) => {
      const drag = dragRef.current;
      if (!drag || native.pointerId !== drag.pointerId) return;
      const dx = native.clientX - drag.startX;
      const dy = native.clientY - drag.startY;
      const raw =
        drag.mode === 'move'
          ? { ...drag.frame, x: drag.frame.x + dx, y: drag.frame.y + dy }
          : {
              ...drag.frame,
              width: Math.max(PANEL_MIN_WIDTH, drag.frame.width + dx),
              height: Math.max(PANEL_MIN_HEIGHT, drag.frame.height + dy),
            };
      const next = clampPanelBounds(raw, window.innerWidth, window.innerHeight);
      frameRef.current = next;
      if (frameRequest.current === null) {
        frameRequest.current = window.requestAnimationFrame(() => {
          frameRequest.current = null;
          setFrame(frameRef.current);
        });
      }
    };
    const end = () => finish();
    listenersRef.current = { move, end };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', end, { once: true });
    window.addEventListener('pointercancel', end, { once: true });
  };

  if (!open) return null;

  if (mode === 'docked') {
    return (
      <div data-detachable-panel={panelId} data-panel-mode="docked" className="contents">
        {children}
      </div>
    );
  }

  // A native pop-out owns its own window; the main shell renders no second copy.
  if (mode === 'window') return null;

  return (
    <section
      data-detachable-panel={panelId}
      data-panel-mode="floating"
      data-floating-panel={panelId}
      aria-label={`${title} floating panel`}
      className="fixed z-[55] flex flex-col overflow-hidden border border-line-strong bg-surface shadow-[0_24px_80px_rgb(var(--shadow)/0.32)]"
      style={{
        left: frame.x,
        top: frame.y,
        width: frame.width,
        height: frame.height,
      }}
    >
      <header
        data-panel-drag
        onPointerDown={(event) => begin('move', event)}
        className="flex h-8 shrink-0 cursor-move touch-none items-center gap-2 border-b border-line bg-panel px-2 select-none"
      >
        <GripHorizontal className="h-3.5 w-3.5 text-faint" aria-hidden="true" />
        <span className="truncate text-[11px] font-semibold uppercase tracking-[0.14em] text-muted">
          {title}
        </span>
        <span className="ml-auto flex items-center gap-0.5">
          <button
            type="button"
            onPointerDown={(event) => event.stopPropagation()}
            onClick={() => onModeChange('docked')}
            title="Dock this panel"
            aria-label="Dock panel"
            data-panel-dock
            className="grid h-6 w-6 place-items-center text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            <PanelBottom className="h-3 w-3" aria-hidden="true" />
          </button>
          {canPopOut ? (
            <button
              type="button"
              onPointerDown={(event) => event.stopPropagation()}
              onClick={onPopOut}
              title="Pop out to a native window"
              aria-label="Pop out to a native window"
              data-panel-popout
              className="grid h-6 w-6 place-items-center text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
            >
              <ExternalLink className="h-3 w-3" aria-hidden="true" />
            </button>
          ) : null}
          <button
            type="button"
            onPointerDown={(event) => event.stopPropagation()}
            onClick={onClose}
            title="Close this panel"
            aria-label="Close panel"
            data-panel-close
            className="grid h-6 w-6 place-items-center text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            <X className="h-3 w-3" aria-hidden="true" />
          </button>
        </span>
      </header>

      <div className="detachable-body relative min-h-0 flex-1 overflow-hidden">{children}</div>

      <div
        role="separator"
        aria-label={`Resize ${title}`}
        onPointerDown={(event) => begin('resize', event)}
        className="absolute bottom-0 right-0 h-4 w-4 cursor-nwse-resize touch-none"
        data-panel-resize
      >
        <span className="pointer-events-none absolute bottom-[3px] right-[3px] h-2.5 w-2.5 border-b-2 border-r-2 border-muted" />
      </div>
    </section>
  );
}
