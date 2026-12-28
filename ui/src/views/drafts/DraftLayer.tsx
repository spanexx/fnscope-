import React, { useEffect, useId, useRef, useState } from 'react';
import {
  checkDraftEdge,
  edgeTargetId,
  edgeTargetKind,
  type DraftLayout,
} from '../../drafts/index';
import type { BlueprintSeverity } from '../../blueprints/blueprintCheck';
import { placePopover, type Rect } from '../nodeViewModel';
import type { SchemaLayout } from '../../schemas/schema';
import type { DraftFnRecord, EdgeTargetKind, FnSchemaEdge, SchemaRecord } from '../../types/index';
import DraftCard from './DraftCard';
import DraftEdgeDialog, { type DraftEdgeDialogState } from './DraftEdgeDialog';
import DraftHover from './DraftHover';
import DraftWires from './DraftWires';
import useDraftBlocks from './useDraftBlocks';

interface DraftLayerProps {
  drafts: DraftFnRecord[];
  /** Worst blueprint finding severity per draft id; absent means clean. */
  severities?: Record<string, BlueprintSeverity>;
  layout: DraftLayout;
  selectedIds: string[];
  /** Draft ids the last apply linked to a generated file. */
  generatedFnIds?: string[];
  zoom: number;
  schemas: SchemaRecord[];
  schemaLayout: SchemaLayout;
  origin: { x: number; y: number };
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
  onFocusDraft: (draftId: string) => void;
  onSelectDraft: (draftId: string, additive: boolean) => void;
  onOpenDraft: (draftId: string) => void;
  onMoveDrafts: (positions: Record<string, { x: number; y: number }>) => void;
  onResizeDraft: (draftId: string, size: { width: number; height: number }) => void;
  onAddDraftEdge: (
    draftId: string,
    targetId: string,
    kind: string,
    label?: string,
    targetKind?: EdgeTargetKind
  ) => void;
  onUpdateDraftEdge: (draftId: string, edge: FnSchemaEdge) => void;
  onRemoveDraftEdge: (draftId: string, edgeId: string) => void;
  onWarning: (message: string) => void;
  onManualAdjust: () => void;
}

interface WireDrag {
  draftId: string;
  x: number;
  y: number;
  clientX: number;
  clientY: number;
  adjusted: boolean;
}

interface HoverState {
  id: string;
  rect: Rect;
  blockers: Rect[];
}

const MOVE_THRESHOLD = 3;

/** Module containers, dashed wires, cards, hover preview and the edge dialog. */
export default function DraftLayer({
  drafts,
  severities = {},
  layout,
  selectedIds,
  generatedFnIds = [],
  zoom,
  schemas,
  schemaLayout,
  origin,
  focusIds = [],
  dimmedIds = new Set<string>(),
  transient = null,
  expandSubtree,
  onGroupDrag,
  onGroupDragEnd,
  onHoverBlock,
  onHoverEdge,
  onFocusDraft,
  onSelectDraft,
  onOpenDraft,
  onMoveDrafts,
  onResizeDraft,
  onAddDraftEdge,
  onUpdateDraftEdge,
  onRemoveDraftEdge,
  onWarning,
  onManualAdjust,
}: DraftLayerProps) {
  const markerId = useId().replace(/:/g, '');
  const rootRef = useRef<HTMLDivElement>(null);
  const [wireDrag, setWireDrag] = useState<WireDrag | null>(null);
  const [dialog, setDialog] = useState<DraftEdgeDialogState | null>(null);
  const [hover, setHover] = useState<HoverState | null>(null);
  const hoverTimer = useRef<number | null>(null);

  const selectedSet = new Set(selectedIds);
  const generatedSet = new Set(generatedFnIds);
  const { display, resizingId, startCardDrag, startResize } = useDraftBlocks({
    layout,
    selectedIds,
    zoom,
    transient,
    expandSubtree,
    onGroupDrag,
    onGroupDragEnd,
    onMoveDrafts,
    onSelectDraft,
    onFocusDraft,
    onResizeDraft,
    onManualAdjust,
  });

  const hoverDraft = hover ? drafts.find((draft) => draft.id === hover.id) ?? null : null;
  const hoverPosition =
    hover && typeof window !== 'undefined'
      ? placePopover(hover.rect, hover.blockers, window.innerWidth, window.innerHeight)
      : { left: 0, top: 0 };
  const dialogCheck = dialog
    ? checkDraftEdge(
        drafts,
        dialog.draftId,
        dialog.targetSchemaId,
        dialog.kind.trim() || 'reads',
        dialog.label.trim(),
        dialog.edgeId,
        dialog.targetKind ?? 'schema'
      )
    : null;

  const toLocal = (event: PointerEvent | React.PointerEvent) => {
    const rect = rootRef.current?.getBoundingClientRect();
    if (!rect) return { x: 0, y: 0 };
    return { x: (event.clientX - rect.left) / zoom, y: (event.clientY - rect.top) / zoom };
  };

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

  useEffect(() => () => cancelHoverClose(), []);

  // Port drag: a dashed line follows the pointer and drops on a Schema Block.
  useEffect(() => {
    if (!wireDrag) return;
    const move = (event: PointerEvent) => {
      const point = toLocal(event);
      const crossed =
        !wireDrag.adjusted &&
        Math.hypot(event.clientX - wireDrag.clientX, event.clientY - wireDrag.clientY) >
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
            }
          : current
      );
    };
    const drop = (event: PointerEvent) => {
      const element = document.elementFromPoint(event.clientX, event.clientY);
      const schemaTarget = element?.closest('[data-schema-id]') as HTMLElement | null;
      const draftTarget = element?.closest('[data-draft-id]') as HTMLElement | null;
      const schemaId = schemaTarget?.dataset.schemaId ?? null;
      const draftId = draftTarget?.dataset.draftId ?? null;
      const targetId = schemaId ?? draftId;
      const targetKind: EdgeTargetKind = schemaId ? 'schema' : 'draft';
      const current = wireDrag;
      setWireDrag(null);
      if (!current.adjusted || !targetId) return;
      if (targetKind === 'draft' && targetId === current.draftId) return;
      setDialog({
        draftId: current.draftId,
        targetSchemaId: targetId,
        targetKind,
        x: event.clientX,
        y: event.clientY,
        kind: targetKind === 'draft' ? 'calls' : 'reads',
        label: '',
      });
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', drop, { once: true });
    return () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', drop);
    };
  }, [wireDrag, zoom, onManualAdjust]);

  useEffect(() => {
    if (!dialog) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') setDialog(null);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [dialog]);

  const startWire = (draftId: string, event: React.PointerEvent) => {
    event.stopPropagation();
    event.preventDefault();
    setHover(null);
    const point = toLocal(event);
    setWireDrag({
      draftId,
      x: point.x,
      y: point.y,
      clientX: event.clientX,
      clientY: event.clientY,
      adjusted: false,
    });
  };

  const showHover = (draftId: string, element: HTMLElement) => {
    if (resizingId) return;
    cancelHoverClose();
    const rect = element.getBoundingClientRect();
    const blockers = Array.from(
      document.querySelectorAll<HTMLElement>('[data-draft-card], [data-schema-card]')
    ).map((card) => {
      const box = card.getBoundingClientRect();
      return { left: box.left, top: box.top, width: box.width, height: box.height };
    });
    setHover({
      id: draftId,
      rect: { left: rect.left, top: rect.top, width: rect.width, height: rect.height },
      blockers,
    });
  };

  const openEdge = (draft: DraftFnRecord, edge: FnSchemaEdge, x: number, y: number) => {
    setHover(null);
    setDialog({
      draftId: draft.id,
      targetSchemaId: edgeTargetId(edge),
      targetKind: edgeTargetKind(edge),
      edgeId: edge.id,
      x,
      y,
      kind: edge.kind,
      label: edge.label || '',
    });
  };

  const saveEdge = () => {
    if (!dialog) return;
    const kind = dialog.kind.trim() || 'reads';
    const label = dialog.label.trim();
    const targetKind = dialog.targetKind ?? 'schema';
    const check = checkDraftEdge(
      drafts,
      dialog.draftId,
      dialog.targetSchemaId,
      kind,
      label,
      dialog.edgeId,
      targetKind
    );
    if (check.verdict !== 'valid') {
      onWarning(check.reason || 'This draft edge cannot be saved');
      return;
    }
    if (dialog.edgeId) {
      onUpdateDraftEdge(dialog.draftId, {
        id: dialog.edgeId,
        fnId: dialog.draftId,
        targetKind,
        targetId: dialog.targetSchemaId,
        ...(targetKind === 'draft'
          ? { targetDraftId: dialog.targetSchemaId }
          : { targetSchemaId: dialog.targetSchemaId }),
        kind,
        ...(label ? { label } : {}),
      });
    } else {
      onAddDraftEdge(
        dialog.draftId,
        dialog.targetSchemaId,
        kind,
        label || undefined,
        targetKind
      );
    }
    setDialog(null);
  };

  return (
    <div
      ref={rootRef}
      data-draft-layer
      className="absolute left-0 top-0"
      style={{ left: origin.x, top: origin.y, width: layout.width, height: layout.height }}
    >
      {layout.modules.map((module) => (
        <div
          key={`module:${module.name}`}
          className="pointer-events-none absolute border border-dashed border-accent/30 bg-accent/5"
          style={{
            left: module.rect.x,
            top: module.rect.y,
            width: module.rect.width,
            height: module.rect.height,
          }}
        >
          <span className="absolute left-2 top-1 font-mono text-[9px] uppercase tracking-[0.12em] text-accent/80">
            {module.name}
          </span>
        </div>
      ))}

      <DraftWires
        drafts={drafts}
        display={display}
        schemaLayout={schemaLayout}
        origin={origin}
        width={layout.width}
        height={layout.height}
        markerId={markerId}
        drag={wireDrag ? { draftId: wireDrag.draftId, x: wireDrag.x, y: wireDrag.y } : null}
        focusIds={focusIds}
        selectedIds={selectedIds}
        dimmedIds={dimmedIds}
        onHoverEdge={onHoverEdge}
        onOpenEdge={openEdge}
      />

      {drafts.map((draft) => {
        const position = display.get(draft.id);
        if (!position) return null;
        return (
          <DraftCard
            key={draft.id}
            draft={draft}
            position={position}
            selected={selectedSet.has(draft.id)}
            resizing={resizingId === draft.id}
            severity={severities[draft.id]}
            generated={generatedSet.has(draft.id)}
            dimmed={dimmedIds.has(draft.id)}
            onHoverEnter={(draftId, element) => {
              onHoverBlock?.(draftId);
              showHover(draftId, element);
            }}
            onHoverLeave={() => {
              onHoverBlock?.(null);
              scheduleHoverClose();
            }}
            onOpen={onOpenDraft}
            onSelect={onSelectDraft}
            onPointerDown={(draftId, event) => {
              setHover(null);
              startCardDrag(draftId, event);
            }}
            onStartWire={startWire}
            onStartResize={(draftId, event) => {
              setHover(null);
              startResize(draftId, event);
            }}
          />
        );
      })}

      {hover && hoverDraft ? (
        <DraftHover
          draft={hoverDraft}
          left={hoverPosition.left}
          top={hoverPosition.top}
          schemas={schemas}
          drafts={drafts}
          onEnter={cancelHoverClose}
          onLeave={scheduleHoverClose}
        />
      ) : null}

      {dialog ? (
        <DraftEdgeDialog
          dialog={dialog}
          targetName={
            (dialog.targetKind === 'draft'
              ? drafts.find((draft) => draft.id === dialog.targetSchemaId)?.name
              : schemas.find((schema) => schema.id === dialog.targetSchemaId)?.name) ||
            dialog.targetSchemaId
          }
          check={dialogCheck}
          editing={Boolean(dialog.edgeId)}
          onChange={(patch) =>
            setDialog((current) => (current ? { ...current, ...patch } : current))
          }
          onSave={saveEdge}
          onCancel={() => setDialog(null)}
          onDelete={() => {
            if (dialog.edgeId) onRemoveDraftEdge(dialog.draftId, dialog.edgeId);
            setDialog(null);
          }}
        />
      ) : null}
    </div>
  );
}
