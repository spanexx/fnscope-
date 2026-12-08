import React, { useEffect, useId, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Database } from 'lucide-react';
import {
  checkConnection,
  schemaFieldPreview,
  SCHEMA_CARD_HEIGHT,
  SCHEMA_CARD_WIDTH,
  type ConnectionCheck,
  type SchemaLayout,
} from '../../lib/schema';
import { isTypingTarget } from '../../lib/shortcuts';
import type { SchemaRecord, SchemaRelation } from '../../lib/types';

interface SchemaLayerProps {
  schemas: SchemaRecord[];
  layout: SchemaLayout;
  selectedIds: string[];
  zoom: number;
  onFocusSchema: (schemaId: string) => void;
  onSelectSchema: (schemaId: string, additive: boolean) => void;
  onMoveSchemas: (positions: Record<string, { x: number; y: number }>) => void;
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

const KIND_OPTIONS = ['hasOne', 'hasMany', 'belongsTo', 'manyToMany'];
const MOVE_THRESHOLD = 3;

/** Cards, ports, wires, freeform dragging and live target validation. */
export default function SchemaLayer({
  schemas,
  layout,
  selectedIds,
  zoom,
  onFocusSchema,
  onSelectSchema,
  onMoveSchemas,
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

  const selectedSet = useMemo(() => new Set(selectedIds), [selectedIds]);
  const display = useMemo(() => {
    const map = new Map(layout.positions);
    if (!cardDrag) return map;
    for (const id of cardDrag.ids) {
      const base = map.get(id);
      if (!base) continue;
      map.set(id, { ...base, x: base.x + cardDrag.dx, y: base.y + cardDrag.dy });
    }
    return map;
  }, [layout.positions, cardDrag]);

  const selectedRelation = selection
    ? schemas
        .find((schema) => schema.id === selection.sourceId)
        ?.relations.find((relation) => relation.id === selection.relationId) ?? null
    : null;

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
      if (moved && !cardDrag.moved) onManualAdjust();
      setCardDrag((current) => (current ? { ...current, dx, dy, moved } : current));
    };
    const drop = () => {
      const moved = cardDrag.moved || Math.hypot(cardDrag.dx, cardDrag.dy) > MOVE_THRESHOLD;
      if (moved) {
        const positions: Record<string, { x: number; y: number }> = {};
        for (const id of cardDrag.ids) {
          const origin = cardDrag.origin[id];
          if (!origin) continue;
          positions[id] = {
            x: Math.round(origin.x + cardDrag.dx),
            y: Math.round(origin.y + cardDrag.dy),
          };
        }
        onMoveSchemas(positions);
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
  }, [cardDrag, zoom, onMoveSchemas, onSelectSchema, onManualAdjust]);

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
    const additive = event.shiftKey;
    if (additive) {
      onSelectSchema(schemaId, true);
      return;
    }
    const ids = selectedSet.has(schemaId) && selectedIds.length > 1 ? selectedIds : [schemaId];
    if (!selectedSet.has(schemaId)) onFocusSchema(schemaId);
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

  const pathFor = (
    from: SchemaBlockPositionLike,
    to: SchemaBlockPositionLike
  ): { path: string; midX: number; midY: number; startX: number; startY: number; endX: number; endY: number } => {
    const vertical = Math.abs(to.x - from.x) < 1;
    if (vertical) {
      const startX = from.x + from.width / 2;
      const startY = from.y + from.height;
      const endX = to.x + to.width / 2;
      const endY = to.y;
      return {
        path: `M ${startX} ${startY} C ${startX} ${startY + 56}, ${endX} ${endY - 56}, ${endX} ${endY}`,
        midX: (startX + endX) / 2,
        midY: (startY + endY) / 2,
        startX,
        startY,
        endX,
        endY,
      };
    }
    const forward = to.x > from.x;
    const startX = forward ? from.x + from.width : from.x;
    const startY = from.y + from.height / 2;
    const endX = forward ? to.x : to.x + to.width;
    const endY = to.y + to.height / 2;
    return {
      path: forward
        ? `M ${startX} ${startY} C ${startX + 58} ${startY}, ${endX - 58} ${endY}, ${endX} ${endY}`
        : `M ${startX} ${startY} C ${startX - 58} ${startY}, ${endX + 58} ${endY}, ${endX} ${endY}`,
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
            viewBox="0 0 8 8"
            refX="7"
            refY="4"
            markerWidth="7"
            markerHeight="7"
            orient="auto-start-reverse"
          >
            <path d="M 0 0 L 8 4 L 0 8 z" fill="currentColor" />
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
          const geometry = pathFor(from, to);
          const source = schemas.find((schema) => schema.id === wire.from);
          const active =
            selection?.sourceId === wire.from && selection.relationId === wire.relationId;
          return (
            <g
              key={`${wire.from}:${wire.relationId}:${wire.to}`}
              className={active ? 'text-accent' : 'text-accent/70'}
            >
              <path
                d={geometry.path}
                fill="none"
                stroke="transparent"
                strokeWidth={16}
                style={{ pointerEvents: 'stroke', cursor: 'pointer' }}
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
                strokeWidth={active ? 2.4 : 1.6}
                markerEnd={`url(#${markerId})`}
              />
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
                {wire.kind}
                {wire.label ? ` · ${wire.label}` : ''}
              </text>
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
        const selected = selectedSet.has(schema.id);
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
            className={`absolute cursor-grab border bg-panel px-3 py-2.5 text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${border}`}
            style={{
              left: position.x,
              top: position.y,
              width: position.width,
              height: position.height,
            }}
            onPointerDown={(event) => {
              if (event.button !== 0) return;
              if ((event.target as HTMLElement).closest('[data-schema-port]')) return;
              event.stopPropagation();
              startCardDrag(schema.id, event);
            }}
            onKeyDown={(event) => {
              if (event.key === 'Enter' || event.key === ' ') {
                event.preventDefault();
                onSelectSchema(schema.id, event.shiftKey);
              }
            }}
          >
            <div className="flex items-center gap-2">
              <span className="border border-accent/40 bg-accent/10 px-1.5 py-0.5 font-mono text-[8.5px] uppercase tracking-[0.12em] text-accent">
                SCHEMA
              </span>
              <span className="truncate font-mono text-[12.5px] font-semibold text-ink">
                {schema.name}
              </span>
              <Database className="ml-auto h-3 w-3 shrink-0 text-faint" aria-hidden="true" />
            </div>
            <div className="mt-1 font-mono text-[9.5px] text-faint">
              {schema.fields.length} fields · {schema.relations.length} relations
            </div>
            <div className="mt-1 space-y-0.5">
              {preview.length ? (
                preview.map((field) => (
                  <div
                    key={field.name}
                    className="flex items-baseline gap-1 font-mono text-[10px] text-muted"
                  >
                    <span className="truncate text-ink">{field.name}</span>
                    <span className="shrink-0 text-faint">{field.fieldType}</span>
                    {field.required ? <span className="shrink-0 text-faint">· req</span> : null}
                  </div>
                ))
              ) : (
                <div className="font-mono text-[10px] text-faint">No fields yet</div>
              )}
              {schema.fields.length > preview.length ? (
                <div className="font-mono text-[9.5px] text-accent">
                  +{schema.fields.length - preview.length} more
                </div>
              ) : null}
            </div>
            <div
              data-schema-port
              data-schema-out
              role="button"
              tabIndex={-1}
              aria-label={`Drag from ${schema.name} to add a relation`}
              title="Drag to another schema to add a relation"
              className="absolute -right-1.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 rounded-full border-2 border-bg bg-accent"
              onPointerDown={(event) => startWire(schema.id, event)}
            />
            <div
              data-schema-port
              data-schema-in
              role="presentation"
              title="Inbound relation"
              className="absolute -left-1.5 top-1/2 h-2.5 w-2.5 -translate-y-1/2 rounded-full border border-line-strong bg-panel"
            />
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
