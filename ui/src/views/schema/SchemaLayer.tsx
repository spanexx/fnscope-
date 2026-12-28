import React, { useEffect, useId, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Database } from 'lucide-react';
import { AnnotateTargetButton } from '../../annotations/AnnotationsContext';
import {
  checkConnection,
  clampSchemaSize,
  constraintPillLabel,
  isCompactSchemaSize,
  schemaFieldPreview,
  SCHEMA_CARD_HEIGHT,
  SCHEMA_CARD_WIDTH,
  type ConnectionCheck,
  type SchemaLayout,
} from '../../schemas/schema';
import { placePopover, type Rect } from '../nodeViewModel';
import {
  blueprintEdgeClass,
  blueprintEdgeTone,
  edgeLabelRevealed,
} from '../../blueprints/blueprintLayout';
import type { BlueprintSeverity } from '../../blueprints/blueprintCheck';
import { isTypingTarget } from '../../state/shortcuts';
import type { SchemaRecord, SchemaRelation } from '../../types/index';

interface SchemaLayerProps {
  schemas: SchemaRecord[];
  /** Worst blueprint finding severity per schema id; absent means clean. */
  severities?: Record<string, BlueprintSeverity>;
  layout: SchemaLayout;
  selectedIds: string[];
  zoom: number;
  /** Blocks with focus (hover or selection); drives label reveal. */
  focusIds?: string[];
  /** Blocks outside the 1-hop focus set; painted at 0.25 opacity. */
  dimmedIds?: Set<string>;
  /** Shared transient group-drag offsets owned by the canvas. */
  transient?: { ids: string[]; dx: number; dy: number } | null;
  /** Expand a card to its downstream subtree for Alt-drag. */
  expandSubtree?: (id: string) => string[];
  /** Report a live group drag so the canvas can paint every layer. */
  onGroupDrag?: (ids: string[], dx: number, dy: number) => void;
  /** Commit a group drag once, on pointerup. */
  onGroupDragEnd?: (ids: string[], dx: number, dy: number) => void;
  /** Hovered block, or null when the pointer leaves. */
  onHoverBlock?: (id: string | null) => void;
  /** Hovered wire endpoints, or nulls when the pointer leaves. */
  onHoverEdge?: (from: string | null, to: string | null) => void;
  onFocusSchema: (schemaId: string) => void;
  onSelectSchema: (schemaId: string, additive: boolean) => void;
  onOpenSchema: (schemaId: string) => void;
  onMoveSchemas: (positions: Record<string, { x: number; y: number }>) => void;
  onResizeSchema: (schemaId: string, size: { width: number; height: number }) => void;
  /** Tell the canvas a human moved something, so auto-fit must not recenter. */
  onManualAdjust: () => void;
  onAddRelation: (sourceId: string, targetId: string, kind: string, label?: string) => void;
  onUpdateRelation: (sourceId: string, relation: SchemaRelation) => void;
  onRerouteRelation: (sourceId: string, relation: SchemaRelation, targetId: string) => void;
  onRemoveRelation: (sourceId: string, relationId: string) => void;
  onWarning: (message: string) => void;
}

interface CardDrag {
  ids: string[];
  startX: number;
  startY: number;
  dx: number;
  dy: number;
  moved: boolean;
  additive: boolean;
  origin: Record<string, { x: number; y: number }>;
}

interface WireDrag {
  mode: 'new' | 'reroute';
  sourceId: string;
  relation?: SchemaRelation;
  kind: string;
  x: number;
  y: number;
  clientX: number;
  clientY: number;
  startClientX: number;
  startClientY: number;
  adjusted: boolean;
  hoverId: string | null;
  check: ConnectionCheck | null;
}

interface PopoverState {
  sourceId: string;
  targetId: string;
  relationId?: string;
  x: number;
  y: number;
}

interface WireSelection {
  sourceId: string;
  relationId: string;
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

interface SchemaHover {
  id: string;
  rect: Rect;
  blockers: Rect[];
}

const KIND_OPTIONS = ['hasOne', 'hasMany', 'belongsTo', 'manyToMany'];
const MOVE_THRESHOLD = 3;

/** Corner dot tone per severity: the canvas never invents a fourth colour. */
const SEVERITY_BADGE: Record<BlueprintSeverity, string> = {
  error: 'bg-err',
  warning: 'bg-warn',
  info: 'bg-accent',
};

/** `1 field` / `2 fields` keeps the compact card counts reading naturally. */
function plural(count: number, word: string): string {
  return `${count} ${word}${count === 1 ? '' : 's'}`;
}

/** Cards, ports, wires, freeform dragging and live target validation. */
export default function SchemaLayer({
  schemas,
  severities = {},
  layout,
  selectedIds,
  zoom,
  focusIds = [],
  dimmedIds = new Set<string>(),
  transient = null,
  expandSubtree,
  onGroupDrag,
  onGroupDragEnd,
  onHoverBlock,
  onHoverEdge,
  onFocusSchema,
  onSelectSchema,
  onOpenSchema,
  onMoveSchemas,
  onResizeSchema,
  onManualAdjust,
  onAddRelation,
  onUpdateRelation,
  onRerouteRelation,
  onRemoveRelation,
  onWarning,
}: SchemaLayerProps) {
  const markerId = useId().replace(/:/g, '');
  const rootRef = useRef<HTMLDivElement>(null);
  const [cardDrag, setCardDrag] = useState<CardDrag | null>(null);
  const [wireDrag, setWireDrag] = useState<WireDrag | null>(null);
  const [selection, setSelection] = useState<WireSelection | null>(null);
  const [popover, setPopover] = useState<PopoverState | null>(null);
  const [kind, setKind] = useState('belongsTo');
  const [label, setLabel] = useState('');
  const [resizeDrag, setResizeDrag] = useState<ResizeDrag | null>(null);
  const resizeRef = useRef<ResizeDrag | null>(null);
  const resizeFrame = useRef<number | null>(null);
  const resizeListeners = useRef<{
    move: (event: PointerEvent) => void;
    end: () => void;
  } | null>(null);
  const [hover, setHover] = useState<SchemaHover | null>(null);
  const hoverTimer = useRef<number | null>(null);

  const selectedSet = useMemo(() => new Set(selectedIds), [selectedIds]);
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
        const size = clampSchemaSize(resizeDrag.width, resizeDrag.height);
        map.set(resizeDrag.id, { ...base, width: size.width, height: size.height });
      }
    }
    return map;
  }, [layout.positions, cardDrag, resizeDrag, transient, onGroupDrag]);

  const selectedRelation = selection
    ? schemas
        .find((schema) => schema.id === selection.sourceId)
        ?.relations.find((relation) => relation.id === selection.relationId) ?? null
    : null;
  const hoverSchema = hover ? schemas.find((schema) => schema.id === hover.id) ?? null : null;
  const hoverPosition =
    hover && typeof window !== 'undefined'
      ? placePopover(hover.rect, hover.blockers, window.innerWidth, window.innerHeight)
      : { left: 0, top: 0 };

  const editingRelation = popover?.relationId
    ? schemas
        .find((schema) => schema.id === popover.sourceId)
        ?.relations.find((relation) => relation.id === popover.relationId) ?? null
    : null;

  useEffect(() => {
    if (selection && !selectedRelation) setSelection(null);
  }, [selection, selectedRelation]);

  useEffect(() => {
    if (!selection) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== 'Delete' && event.key !== 'Backspace') return;
      if (isTypingTarget(event.target)) return;
      event.preventDefault();
      onRemoveRelation(selection.sourceId, selection.relationId);
      setSelection(null);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [selection, onRemoveRelation]);

  const toScene = (event: PointerEvent) => {
    const rect = rootRef.current?.getBoundingClientRect();
    if (!rect) return { x: 0, y: 0 };
    return { x: (event.clientX - rect.left) / zoom, y: (event.clientY - rect.top) / zoom };
  };

  // Freeform card drag: below the threshold it stays a click.
  useEffect(() => {
    if (!cardDrag) return;
    const move = (event: PointerEvent) => {
      const dx = (event.clientX - cardDrag.startX) / zoom;
      const dy = (event.clientY - cardDrag.startY) / zoom;
      const moved = cardDrag.moved || Math.hypot(dx, dy) > MOVE_THRESHOLD;
      if (moved && !cardDrag.moved) {
        onManualAdjust();
        // One state change at the threshold; the transient offsets own the paint.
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
            const origin = cardDrag.origin[id];
            if (!origin) continue;
            positions[id] = {
              x: Math.round(origin.x + dx),
              y: Math.round(origin.y + dy),
            };
          }
          onMoveSchemas(positions);
        }
      } else if (!cardDrag.additive) {
        onSelectSchema(cardDrag.ids[0], false);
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
    onMoveSchemas,
    onSelectSchema,
    onManualAdjust,
    onGroupDrag,
    onGroupDragEnd,
  ]);

  const cancelHoverClose = () => {
    if (hoverTimer.current !== null) {
      window.clearTimeout(hoverTimer.current);
      hoverTimer.current = null;
    }
  };

  const scheduleHoverClose = () => {
    cancelHoverClose();
    hoverTimer.current = window.setTimeout(() => {
      hoverTimer.current = null;
      setHover(null);
    }, 160);
  };

  useEffect(
    () => () => {
      cancelHoverClose();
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

  /** Ends the gesture, drops its listeners and persists the final footprint. */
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
    if (drag?.moved) onResizeSchema(drag.id, clampSchemaSize(drag.width, drag.height));
  };

  const startResize = (schemaId: string, event: React.PointerEvent<HTMLElement>) => {
    if (event.button !== 0) return;
    event.stopPropagation();
    event.preventDefault();
    const position = display.get(schemaId);
    if (!position) return;
    if (resizeListeners.current) commitResize();
    onManualAdjust();
    setHover(null);
    const drag: ResizeDrag = {
      id: schemaId,
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      width: position.width,
      height: position.height,
      moved: false,
    };
    resizeRef.current = drag;
    setResizeDrag({ ...drag });

    /**
     * Window listeners own the whole gesture: the handle can leave the pointer,
     * and React re-renders cannot orphan the move handler mid-drag. A clamped
     * axis slides its own origin so reversing answers on the next pixel.
     */
    const move = (native: PointerEvent) => {
      if (native.pointerId !== drag.pointerId) return;
      const rawWidth = drag.width + (native.clientX - drag.startX) / zoom;
      const rawHeight = drag.height + (native.clientY - drag.startY) / zoom;
      const size = clampSchemaSize(rawWidth, rawHeight);
      if (size.width !== rawWidth) drag.startX = native.clientX;
      if (size.height !== rawHeight) drag.startY = native.clientY;
      drag.width = size.width;
      drag.height = size.height;
      drag.moved = true;
      // Coalesce to one paint per frame so a fast drag cannot outrun React.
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

  // Wire drag: outbound port or a detached target endpoint.
  useEffect(() => {
    if (!wireDrag) return;
    const move = (event: PointerEvent) => {
      const point = toScene(event);
      const target = document
        .elementFromPoint(event.clientX, event.clientY)
        ?.closest('[data-schema-id]') as HTMLElement | null;
      const hoverId = target?.dataset.schemaId ?? null;
      const source = schemas.find((schema) => schema.id === wireDrag.sourceId);
      const candidate = hoverId ? schemas.find((schema) => schema.id === hoverId) : null;
      const check =
        source && candidate
          ? checkConnection(
              source,
              candidate,
              wireDrag.mode === 'reroute' ? wireDrag.relation?.kind ?? '' : '',
              wireDrag.relation?.id
            )
          : null;
      const crossed =
        !wireDrag.adjusted &&
        Math.hypot(event.clientX - wireDrag.startClientX, event.clientY - wireDrag.startClientY) >
          MOVE_THRESHOLD;
      if (crossed) onManualAdjust();
      setWireDrag((current) =>
        current
          ? {
              ...current,
              x: point.x,
              y: point.y,
              clientX: event.clientX,
              clientY: event.clientY,
              adjusted: current.adjusted || crossed,
              hoverId,
              check,
            }
          : current
      );
    };
    const drop = (event: PointerEvent) => {
      const target = document
        .elementFromPoint(event.clientX, event.clientY)
        ?.closest('[data-schema-id]') as HTMLElement | null;
      const targetId = target?.dataset.schemaId ?? null;
      const current = wireDrag;
      setWireDrag(null);
      if (!current.adjusted) {
        if (current.mode === 'reroute' && current.relation) {
          setSelection({ sourceId: current.sourceId, relationId: current.relation.id });
        }
        return;
      }
      if (targetId) {
        const source = schemas.find((schema) => schema.id === current.sourceId);
        const candidate = schemas.find((schema) => schema.id === targetId);
        if (!source || !candidate) return;
        const check = checkConnection(
          source,
          candidate,
          current.mode === 'reroute' ? current.relation?.kind ?? '' : '',
          current.relation?.id
        );
        if (check.verdict === 'invalid') {
          onWarning(check.reason);
          return;
        }
        if (current.mode === 'reroute' && current.relation) {
          onRerouteRelation(current.sourceId, current.relation, targetId);
        } else {
          setKind(current.kind || 'belongsTo');
          setLabel('');
          setPopover({ sourceId: current.sourceId, targetId, x: event.clientX, y: event.clientY });
        }
        return;
      }
      if (current.mode === 'reroute' && current.relation) {
        onRemoveRelation(current.sourceId, current.relation.id);
      }
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', drop, { once: true });
    return () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', drop);
    };
  }, [wireDrag, schemas, zoom, onWarning, onRerouteRelation, onRemoveRelation, onManualAdjust]);

  const startCardDrag = (schemaId: string, event: React.PointerEvent) => {
    setHover(null);
    onHoverBlock?.(schemaId);
    const additive = event.shiftKey;
    if (additive) {
      onSelectSchema(schemaId, true);
      return;
    }
    const subtree =
      event.altKey && expandSubtree ? expandSubtree(schemaId) : null;
    const ids =
      subtree ??
      (selectedSet.has(schemaId) && selectedIds.length > 1 ? selectedIds : [schemaId]);
    if (!subtree && !selectedSet.has(schemaId)) onFocusSchema(schemaId);
    const origin: Record<string, { x: number; y: number }> = {};
    for (const id of ids) {
      const position = layout.positions.get(id);
      if (position) origin[id] = { x: position.x, y: position.y };
    }
    setCardDrag({
      ids,
      startX: event.clientX,
      startY: event.clientY,
      dx: 0,
      dy: 0,
      moved: false,
      additive: false,
      origin,
    });
  };

  const startWire = (sourceId: string, event: React.PointerEvent) => {
    event.stopPropagation();
    event.preventDefault();
    setHover(null);
    const point = toScene(event.nativeEvent);
    setSelection(null);
    setWireDrag({
      mode: 'new',
      sourceId,
      kind: '',
      x: point.x,
      y: point.y,
      clientX: event.clientX,
      clientY: event.clientY,
      startClientX: event.clientX,
      startClientY: event.clientY,
      adjusted: false,
      hoverId: null,
      check: null,
    });
  };

  const startReroute = (sourceId: string, relation: SchemaRelation, event: React.PointerEvent) => {
    event.stopPropagation();
    event.preventDefault();
    const point = toScene(event.nativeEvent);
    setSelection(null);
    setWireDrag({
      mode: 'reroute',
      sourceId,
      relation,
      kind: relation.kind,
      x: point.x,
      y: point.y,
      clientX: event.clientX,
      clientY: event.clientY,
      startClientX: event.clientX,
      startClientY: event.clientY,
      adjusted: false,
      hoverId: null,
      check: null,
    });
  };

  const openRelation = (
    sourceId: string,
    relation: SchemaRelation,
    event: React.MouseEvent
  ) => {
    setHover(null);
    setSelection({ sourceId, relationId: relation.id });
    setKind(relation.kind);
    setLabel(relation.label || '');
    setPopover({
      sourceId,
      targetId: relation.targetSchemaId,
      relationId: relation.id,
      x: event.clientX,
      y: event.clientY,
    });
  };

  const closePopover = () => setPopover(null);

  const popoverCheck = (() => {
    if (!popover) return null;
    const source = schemas.find((schema) => schema.id === popover.sourceId);
    const target = schemas.find((schema) => schema.id === popover.targetId);
    if (!source || !target) return null;
    return checkConnection(
      source,
      target,
      kind.trim() || 'belongsTo',
      popover.relationId
    );
  })();

  const savePopover = () => {
    if (!popover || popoverCheck?.verdict === 'invalid') return;
    const trimmedKind = kind.trim() || 'belongsTo';
    const trimmedLabel = label.trim();
    if (popover.relationId) {
      onUpdateRelation(popover.sourceId, {
        id: popover.relationId,
        kind: trimmedKind,
        targetSchemaId: popover.targetId,
        ...(trimmedLabel ? { label: trimmedLabel } : {}),
      });
    } else {
      onAddRelation(popover.sourceId, popover.targetId, trimmedKind, trimmedLabel || undefined);
    }
    closePopover();
  };

  const removePopover = () => {
    if (popover?.relationId) onRemoveRelation(popover.sourceId, popover.relationId);
    closePopover();
  };

  /**
   * Field-row anchor used when the hint names a real field; otherwise the card
   * centre. Outbound wires leave the right edge, inbound wires enter the left.
   */
  const rowAnchor = (
    schemaId: string,
    position: SchemaBlockPositionLike,
    hint: string
  ): number => {
    const schema = schemas.find((entry) => entry.id === schemaId);
    const field = hint
      ? schema?.fields.find(
          (entry) =>
            entry.name.toLowerCase() === hint.toLowerCase() ||
            hint.toLowerCase().includes(entry.name.toLowerCase())
        )
      : undefined;
    if (!field) return position.y + position.height / 2;
    const index = schema?.fields.indexOf(field) ?? -1;
    if (index < 0) return position.y + position.height / 2;
    // Header is ~42px; rows are 13px apart in the compact card.
    return Math.min(position.y + position.height - 10, position.y + 48 + index * 13);
  };

  const pathFor = (
    from: SchemaBlockPositionLike,
    to: SchemaBlockPositionLike,
    fromId: string,
    toId: string,
    hint: string
  ): { path: string; midX: number; midY: number; startX: number; startY: number; endX: number; endY: number } => {
    // Side-aware ports: never route an outbound edge back out the left gutter.
    const startX = from.x + from.width;
    const startY = rowAnchor(fromId, from, hint);
    const endX = to.x;
    const endY = rowAnchor(toId, to, hint);
    const bend = Math.max(48, Math.abs(endX - startX) / 2);
    return {
      path: `M ${startX} ${startY} C ${startX + bend} ${startY}, ${endX - bend} ${endY}, ${endX} ${endY}`,
      midX: (startX + endX) / 2,
      midY: (startY + endY) / 2 - 6,
      startX,
      startY,
      endX,
      endY,
    };
  };

  return (
    <div
      ref={rootRef}
      data-schema-layer
      className="absolute left-0 top-0"
      style={{ width: layout.width, height: layout.height }}
    >
      <svg
        className="pointer-events-none absolute inset-0 overflow-visible"
        width={layout.width}
        height={layout.height}
        aria-hidden="true"
      >
        <defs>
          <marker
            id={markerId}
            viewBox="0 0 7 7"
            refX="6"
            refY="3.5"
            markerWidth="6"
            markerHeight="6"
            orient="auto-start-reverse"
          >
            <path d="M 0 0.6 L 7 3.5 L 0 6.4 z" fill="currentColor" />
          </marker>
        </defs>
        {layout.wires.map((wire) => {
          if (
            wireDrag?.mode === 'reroute' &&
            wireDrag.sourceId === wire.from &&
            wireDrag.relation?.id === wire.relationId
          ) {
            return null;
          }
          const from = display.get(wire.from);
          const to = display.get(wire.to);
          if (!from || !to) return null;
          const geometry = pathFor(from, to, wire.from, wire.to, wire.label || '');
          const source = schemas.find((schema) => schema.id === wire.from);
          const active =
            selection?.sourceId === wire.from && selection.relationId === wire.relationId;
          const touchesSelection =
            selectedSet.has(wire.from) || selectedSet.has(wire.to);
          const highlighted = active || touchesSelection;
          const revealed = edgeLabelRevealed(focusIds, selectedIds, wire.from, wire.to);
          const toneClass = blueprintEdgeClass(blueprintEdgeTone(wire.kind));
          const dimmed = dimmedIds.has(wire.from) && dimmedIds.has(wire.to);
          return (
            <g
              key={`${wire.from}:${wire.relationId}:${wire.to}`}
              className={`${toneClass} ${dimmed ? 'opacity-25' : ''}`}
            >
              <path
                d={geometry.path}
                fill="none"
                stroke="transparent"
                strokeWidth={16}
                style={{ pointerEvents: 'stroke', cursor: 'pointer' }}
                onMouseEnter={() => onHoverEdge?.(wire.from, wire.to)}
                onMouseLeave={() => onHoverEdge?.(null, null)}
                onClick={(event) => {
                  const relation = source?.relations.find(
                    (entry) => entry.id === wire.relationId
                  );
                  if (relation) openRelation(wire.from, relation, event);
                }}
              />
              <path
                d={geometry.path}
                fill="none"
                stroke="currentColor"
                strokeWidth={highlighted ? 2.4 : 1.6}
                markerEnd={`url(#${markerId})`}
              />
              {revealed ? (
                <text
                  x={geometry.midX}
                  y={geometry.midY}
                  textAnchor="middle"
                  fill="currentColor"
                  fontSize="9.5"
                  fontFamily="var(--font-mono)"
                  style={{
                    paintOrder: 'stroke',
                    stroke: 'rgb(var(--panel))',
                    strokeWidth: 4,
                    pointerEvents: 'auto',
                    cursor: 'pointer',
                  }}
                  onClick={(event) => {
                    const relation = source?.relations.find(
                      (entry) => entry.id === wire.relationId
                    );
                    if (relation) openRelation(wire.from, relation, event);
                  }}
                >
                  → {wire.kind}
                  {wire.label ? ` · ${wire.label}` : ''}
                </text>
              ) : null}
              {active ? (
                <>
                  <circle
                    cx={geometry.startX}
                    cy={geometry.startY}
                    r={4}
                    fill="rgb(var(--panel))"
                    stroke="rgb(var(--accent))"
                    strokeWidth={2}
                    style={{ pointerEvents: 'none' }}
                  />
                  <circle
                    cx={geometry.endX}
                    cy={geometry.endY}
                    r={5}
                    fill="rgb(var(--accent))"
                    stroke="rgb(var(--bg))"
                    strokeWidth={2}
                    style={{ pointerEvents: 'auto', cursor: 'crosshair' }}
                    onPointerDown={(event) => {
                      const relation = source?.relations.find(
                        (entry) => entry.id === wire.relationId
                      );
                      if (relation) startReroute(wire.from, relation, event);
                    }}
                  />
                </>
              ) : null}
            </g>
          );
        })}
        {wireDrag ? (
          <path
            d={`M ${
              (display.get(wireDrag.sourceId)?.x ?? 0) +
              (display.get(wireDrag.sourceId)?.width ?? SCHEMA_CARD_WIDTH)
            } ${
              (display.get(wireDrag.sourceId)?.y ?? 0) + SCHEMA_CARD_HEIGHT / 2
            } L ${wireDrag.x} ${wireDrag.y}`}
            stroke="rgb(var(--accent))"
            strokeDasharray="5 4"
            strokeWidth={1.5}
            fill="none"
          />
        ) : null}
      </svg>

      {schemas.map((schema) => {
        const position = display.get(schema.id);
        if (!position) return null;
        const preview = schemaFieldPreview(schema);
        const compact = isCompactSchemaSize(position.width, position.height);
        const resizing = resizeDrag?.id === schema.id;
        // The card reflows with its footprint: labels abbreviate, the icon drops,
        // and the preview shows only the rows that fit the current height.
        const narrow = position.width < 205;
        const stacked = position.width < 168;
        const rowBudget = compact
          ? 0
          : Math.max(0, Math.floor((position.height - 60) / 13));
        const visibleFields = preview.slice(0, rowBudget);
        const hiddenFields = schema.fields.length - visibleFields.length;
        const selected = selectedSet.has(schema.id);
        const severity = severities[schema.id];
        const hovered = wireDrag?.hoverId === schema.id;
        const verdict = hovered ? wireDrag?.check?.verdict ?? 'valid' : null;
        const border = hovered
          ? verdict === 'invalid'
            ? 'border-err'
            : verdict === 'warning'
              ? 'border-warn'
              : 'border-accent'
          : selected
            ? 'border-accent'
            : 'border-line-strong hover:border-muted';
        return (
          <div
            key={schema.id}
            data-schema-id={schema.id}
            data-schema-card
            role="button"
            tabIndex={0}
            aria-label={`Schema ${schema.name}`}
            className={`group absolute overflow-hidden border bg-panel px-3 py-2.5 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
              resizing
                ? 'z-20 cursor-nwse-resize select-none border-accent shadow-[0_0_0_1px_rgb(var(--accent))]'
                : 'cursor-grab transition-colors'
            } ${border} ${dimmedIds.has(schema.id) ? 'opacity-25' : ''}`}
            style={{
              left: position.x,
              top: position.y,
              width: position.width,
              height: position.height,
            }}
            onMouseEnter={(event) => {
              if (resizing) return;
              onHoverBlock?.(schema.id);
              cancelHoverClose();
              const rect = event.currentTarget.getBoundingClientRect();
              const blockers = Array.from(
                document.querySelectorAll<HTMLElement>('[data-schema-card]')
              ).map((card) => {
                const box = card.getBoundingClientRect();
                return {
                  left: box.left,
                  top: box.top,
                  width: box.width,
                  height: box.height,
                };
              });
              setHover({
                id: schema.id,
                rect: { left: rect.left, top: rect.top, width: rect.width, height: rect.height },
                blockers,
              });
            }}
            onMouseLeave={scheduleHoverClose}
            onPointerLeave={() => onHoverBlock?.(null)}
            onDoubleClick={(event) => {
              event.stopPropagation();
              if ((event.target as HTMLElement).closest('[data-schema-resize]')) return;
              if ((event.target as HTMLElement).closest('[data-annotate-target]')) return;
              onOpenSchema(schema.id);
            }}
            onPointerDown={(event) => {
              if (event.button !== 0) return;
              if ((event.target as HTMLElement).closest('[data-schema-port]')) return;
              if ((event.target as HTMLElement).closest('[data-schema-resize]')) return;
              if ((event.target as HTMLElement).closest('[data-annotate-target]')) return;
              event.stopPropagation();
              startCardDrag(schema.id, event);
            }}
            onKeyDown={(event) => {
              if ((event.target as HTMLElement).closest('[data-annotate-target]')) return;
              if (event.key === 'Enter') {
                event.preventDefault();
                onOpenSchema(schema.id);
              } else if (event.key === ' ') {
                event.preventDefault();
                onSelectSchema(schema.id, event.shiftKey);
              }
            }}
          >
            {severity ? (
              <span
                data-blueprint-badge
                role="status"
                aria-label={`${severity} blueprint finding`}
                title={`Blueprint finding: ${severity}`}
                className={`pointer-events-none absolute left-1 top-1 h-2 w-2 rounded-full ${SEVERITY_BADGE[severity]}`}
              />
            ) : null}
            <AnnotateTargetButton
              targetKind="schema"
              targetId={schema.id}
              targetName={schema.name}
              className="absolute right-1 top-1 z-20 h-5 px-1"
            />
            <div className="flex min-w-0 items-center gap-2 pr-7">
              <span className="shrink-0 border border-accent/40 bg-accent/10 px-1.5 py-0.5 font-mono text-[8.5px] uppercase tracking-[0.12em] text-accent">
                SCHEMA
              </span>
              <span
                className={`min-w-0 flex-1 truncate font-mono font-semibold text-ink ${
                  narrow ? 'text-[11.5px]' : 'text-[12.5px]'
                }`}
                title={schema.name}
              >
                {schema.name}
              </span>
              {stacked ? null : (
                <Database className="h-3 w-3 shrink-0 text-faint" aria-hidden="true" />
              )}
            </div>
            <div
              className="mt-1 flex items-center gap-1 overflow-hidden whitespace-nowrap font-mono text-[9.5px] text-faint"
              title={`${plural(schema.fields.length, 'field')} · ${plural(schema.relations.length, 'relation')}`}
            >
              <span className="truncate text-ink/70">
                {narrow ? `${schema.fields.length}f` : plural(schema.fields.length, 'field')}
              </span>
              <span className="shrink-0">·</span>
              <span className="truncate">
                {narrow ? `${schema.relations.length}r` : plural(schema.relations.length, 'relation')}
              </span>
            </div>
            {compact || rowBudget <= 0 ? null : (
              <div className="mt-1 overflow-hidden">
                {visibleFields.length ? (
                  visibleFields.map((field) => (
                    <div
                      key={field.name}
                      className="flex min-w-0 items-baseline gap-1 font-mono text-[10px] leading-[13px] text-muted"
                    >
                      <span className="min-w-0 flex-1 truncate text-ink">{field.name}</span>
                      {narrow ? null : (
                        <span className="max-w-[46%] shrink-0 truncate text-faint">
                          {field.fieldType}
                        </span>
                      )}
                      {field.required ? (
                        <span className="shrink-0 text-faint">{narrow ? 'req' : '· req'}</span>
                      ) : null}
                    </div>
                  ))
                ) : (
                  <div className="font-mono text-[10px] leading-[13px] text-faint">
                    No fields yet
                  </div>
                )}
                {hiddenFields > 0 ? (
                  <div className="truncate font-mono text-[9.5px] leading-[13px] text-accent">
                    +{hiddenFields} more
                  </div>
                ) : null}
              </div>
            )}
            <div
              data-schema-port
              data-schema-out
              role="button"
              tabIndex={-1}
              aria-label={`Drag from ${schema.name} to add a relation`}
              title="Drag to another schema to add a relation"
              className="absolute -right-1.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 rounded-full border-2 border-bg bg-accent opacity-50 transition-opacity group-hover:opacity-100 group-focus-within:opacity-100"
              onPointerDown={(event) => startWire(schema.id, event)}
            />
            <div
              data-schema-port
              data-schema-in
              role="presentation"
              title="Inbound relation"
              className="absolute -left-1.5 top-1/2 h-2.5 w-2.5 -translate-y-1/2 rounded-full border border-line-strong bg-panel opacity-50 transition-opacity group-hover:opacity-100 group-focus-within:opacity-100"
            />
            <div
              data-schema-resize
              role="button"
              tabIndex={-1}
              aria-label={`Resize ${schema.name}`}
              title="Drag to resize; minimize to hide the field list"
              className={`absolute bottom-0 right-0 h-5 w-5 cursor-nwse-resize touch-none focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                resizing ? 'text-accent' : 'text-muted/70 hover:text-ink'
              }`}
              onPointerDown={(event) => startResize(schema.id, event)}
            >
              <span className="pointer-events-none absolute bottom-[3px] right-[3px] h-2.5 w-2.5 border-b-2 border-r-2 border-current" />
            </div>
          </div>
        );
      })}

      {wireDrag?.hoverId && wireDrag.check ? (
        <div
          className={`fixed z-50 max-w-[260px] border px-2 py-1 font-mono text-[10px] shadow-lg ${
            wireDrag.check.verdict === 'invalid'
              ? 'border-err bg-panel text-err'
              : wireDrag.check.verdict === 'warning'
                ? 'border-warn bg-panel text-warn'
                : 'border-accent bg-panel text-accent'
          }`}
          style={{ left: wireDrag.clientX + 14, top: wireDrag.clientY + 14 }}
        >
          {wireDrag.check.reason}
        </div>
      ) : null}

      {hover && hoverSchema
        ? createPortal(
            <div
              role="tooltip"
              data-schema-hover
              aria-label={`${hoverSchema.name} fields`}
              className="fixed z-50 max-h-[260px] w-[320px] overflow-y-auto overscroll-contain border border-line-strong bg-panel p-2.5 shadow-2xl"
              style={{ left: hoverPosition.left, top: hoverPosition.top }}
              onMouseEnter={cancelHoverClose}
              onMouseLeave={scheduleHoverClose}
            >
              <div className="flex flex-wrap items-center gap-1.5">
                <span className="border border-accent/40 bg-accent/10 px-1.5 py-0.5 font-mono text-[8.5px] uppercase tracking-[0.12em] text-accent">
                  SCHEMA
                </span>
                <span className="font-mono text-[12px] font-semibold text-ink">
                  {hoverSchema.name}
                </span>
                <span className="font-mono text-[9.5px] text-faint">
                  {plural(hoverSchema.fields.length, 'field')} ·{' '}
                  {plural(hoverSchema.relations.length, 'relation')}
                </span>
              </div>
              {hoverSchema.description ? (
                <p className="mt-1 text-[11.5px] leading-4 text-muted">{hoverSchema.description}</p>
              ) : null}
              <div className="mt-2 font-mono text-[9px] uppercase tracking-[0.12em] text-faint">
                Fields
              </div>
              <div className="mt-1 space-y-1">
                {hoverSchema.fields.length ? (
                  hoverSchema.fields.map((field) => (
                    <div key={field.id || field.name}>
                      <div className="flex items-baseline gap-1 font-mono text-[10.5px]">
                        <span className="truncate text-ink">{field.name}</span>
                        <span className="shrink-0 text-faint">{field.fieldType}</span>
                        {field.required ? (
                          <span className="shrink-0 text-faint">· required</span>
                        ) : null}
                      </div>
                      {Object.keys(field.constraints).length ? (
                        <div className="mt-0.5 flex flex-wrap gap-1">
                          {Object.entries(field.constraints).map(([key, value]) => (
                            <span
                              key={key}
                              className="border border-line px-1 py-0.5 font-mono text-[9px] text-muted"
                            >
                              {constraintPillLabel(key, value)}
                            </span>
                          ))}
                        </div>
                      ) : null}
                    </div>
                  ))
                ) : (
                  <div className="font-mono text-[10px] text-faint">No fields yet</div>
                )}
              </div>
            </div>,
            document.body
          )
        : null}

      {popover
        ? createPortal(
            <div
              role="dialog"
              aria-label={popover.relationId ? 'Edit relation' : 'New relation'}
              className="fixed z-40 w-[264px] border border-line-strong bg-panel p-2.5 shadow-2xl"
              style={{
                left: Math.min(window.innerWidth - 276, Math.max(8, popover.x + 12)),
                top: Math.min(window.innerHeight - 200, Math.max(8, popover.y - 36)),
              }}
              onClick={(event) => event.stopPropagation()}
            >
              <div className="mb-2 font-mono text-[9px] uppercase tracking-[0.14em] text-faint">
                {popover.relationId ? 'Edit relation' : 'New relation'}
              </div>
              <label className="mb-1 block">
                <span className="mb-0.5 block font-mono text-[9px] uppercase tracking-[0.12em] text-faint">
                  Kind
                </span>
                <input
                  className="h-7 w-full rounded border border-line bg-bg px-1.5 font-mono text-[11px]"
                  list="fnscope-schema-relation-kinds"
                  value={kind}
                  onChange={(event) => setKind(event.target.value)}
                  autoFocus
                />
              </label>
              <label className="mb-2 block">
                <span className="mb-0.5 block font-mono text-[9px] uppercase tracking-[0.12em] text-faint">
                  Label
                </span>
                <input
                  className="h-7 w-full rounded border border-line bg-bg px-1.5 font-mono text-[11px]"
                  value={label}
                  placeholder="optional"
                  onChange={(event) => setLabel(event.target.value)}
                />
              </label>
              {popoverCheck ? (
                <div
                  className={`mb-2 border px-1.5 py-1 font-mono text-[9.5px] ${
                    popoverCheck.verdict === 'invalid'
                      ? 'border-err/50 bg-err/10 text-err'
                      : popoverCheck.verdict === 'warning'
                        ? 'border-warn/50 bg-warn/10 text-warn'
                        : 'border-line text-faint'
                  }`}
                >
                  {popoverCheck.reason}
                </div>
              ) : null}
              <datalist id="fnscope-schema-relation-kinds">
                {KIND_OPTIONS.map((option) => (
                  <option key={option} value={option} />
                ))}
              </datalist>
              <div className="flex items-center gap-1">
                {popover.relationId ? (
                  <button
                    type="button"
                    className="h-7 border border-err/40 bg-err/10 px-2 font-mono text-[10px] text-err"
                    onClick={removePopover}
                  >
                    Remove
                  </button>
                ) : null}
                <span className="flex-1" />
                <button
                  type="button"
                  className="h-7 border border-line px-2 font-mono text-[10px] text-muted"
                  onClick={closePopover}
                >
                  Cancel
                </button>
                <button
                  type="button"
                  disabled={popoverCheck?.verdict === 'invalid'}
                  className="h-7 border border-accent bg-accent px-2 font-mono text-[10px] text-accent-ink disabled:cursor-not-allowed disabled:opacity-40"
                  onClick={savePopover}
                >
                  Save
                </button>
              </div>
            </div>,
            document.body
          )
        : null}
    </div>
  );
}

/** Structural position used by wire routing; width/height are always present here. */
type SchemaBlockPositionLike = {
  x: number;
  y: number;
  width: number;
  height: number;
};
