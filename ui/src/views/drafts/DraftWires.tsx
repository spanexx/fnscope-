import React from 'react';
import {
  draftEdgeLabel,
  edgeTargetId,
  edgeTargetKind,
  type DraftBlockPosition,
} from '../../drafts/index';
import {
  blueprintEdgeClass,
  blueprintEdgeTone,
  edgeLabelRevealed,
} from '../../blueprints/blueprintLayout';
import type { SchemaLayout } from '../../schemas/schema';
import type { DraftFnRecord, FnSchemaEdge } from '../../types/index';

interface DraftWiresProps {
  drafts: DraftFnRecord[];
  display: Map<string, DraftBlockPosition>;
  schemaLayout: SchemaLayout;
  origin: { x: number; y: number };
  width: number;
  height: number;
  markerId: string;
  drag: { draftId: string; x: number; y: number } | null;
  focusIds?: string[];
  selectedIds?: string[];
  dimmedIds?: Set<string>;
  onHoverEdge?: (from: string | null, to: string | null) => void;
  onOpenEdge: (draft: DraftFnRecord, edge: FnSchemaEdge, x: number, y: number) => void;
}

/** Dashed draft→schema wires plus the live wire being dragged from a port. */
export default function DraftWires({
  drafts,
  display,
  schemaLayout,
  origin,
  width,
  height,
  markerId,
  drag,
  focusIds = [],
  selectedIds = [],
  dimmedIds = new Set<string>(),
  onHoverEdge,
  onOpenEdge,
}: DraftWiresProps) {
  const pathFor = (from: { x: number; y: number }, to: { x: number; y: number }) => {
    const belly = Math.max(42, Math.abs(to.x - from.x) / 2);
    const forward = to.x >= from.x;
    return `M ${from.x} ${from.y} C ${forward ? from.x + belly : from.x - belly} ${from.y}, ${
      forward ? to.x - belly : to.x + belly
    } ${to.y}, ${to.x} ${to.y}`;
  };

  const schemaPoint = (targetSchemaId: string) => {
    const position = schemaLayout.positions.get(targetSchemaId);
    if (!position) return null;
    return { x: position.x - origin.x, y: position.y - origin.y + position.height / 2 };
  };
  const draftPoint = (targetDraftId: string) => {
    const position = display.get(targetDraftId);
    if (!position) return null;
    return { x: position.x, y: position.y + position.height / 2 };
  };

  const dragFrom = drag ? display.get(drag.draftId) : null;

  return (
    <svg
      className="pointer-events-none absolute inset-0 overflow-visible"
      width={width}
      height={height}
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
      {drafts.flatMap((draft) =>
        draft.edges.map((edge) => {
          const from = display.get(draft.id);
          const targetId = edgeTargetId(edge);
          const explicit = edgeTargetKind(edge);
          const to =
            explicit === 'draft'
              ? draftPoint(targetId) ?? schemaPoint(targetId)
              : schemaPoint(targetId) ?? draftPoint(targetId);
          if (!from || !to) return null;
          const start = { x: from.x + from.width, y: from.y + from.height / 2 };
          const path = pathFor(start, to);
          const midX = (start.x + to.x) / 2;
          const midY = (start.y + to.y) / 2 - 6;
          const revealed = edgeLabelRevealed(focusIds, selectedIds, draft.id, targetId);
          const toneClass = blueprintEdgeClass(blueprintEdgeTone(edge.kind));
          const dimmed = dimmedIds.has(draft.id) && dimmedIds.has(targetId);
          return (
            <g
              key={`draft-edge:${draft.id}:${edge.id}`}
              data-draft-edge
              data-draft-edge-id={edge.id}
              data-draft-edge-target={targetId}
              className={`${toneClass} ${dimmed ? 'opacity-25' : ''}`}
            >
              <path
                d={path}
                fill="none"
                stroke="transparent"
                strokeWidth={14}
                style={{ pointerEvents: 'stroke', cursor: 'pointer', strokeDasharray: '5 4' }}
                onMouseEnter={() => onHoverEdge?.(draft.id, targetId)}
                onMouseLeave={() => onHoverEdge?.(null, null)}
                onClick={(event) => onOpenEdge(draft, edge, event.clientX, event.clientY)}
              />
              <path
                d={path}
                fill="none"
                stroke="currentColor"
                strokeWidth={1.6}
                strokeDasharray="5 4"
                markerEnd={`url(#${markerId})`}
                style={{ pointerEvents: 'none' }}
              />
              {revealed ? (
                <text
                  x={midX}
                  y={midY}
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
                  onClick={(event) => onOpenEdge(draft, edge, event.clientX, event.clientY)}
                >
                  {draftEdgeLabel(edge)}
                </text>
              ) : null}
            </g>
          );
        })
      )}
      {drag ? (
        <path
          d={`M ${(dragFrom?.x ?? 0) + (dragFrom?.width ?? 0)} ${
            (dragFrom?.y ?? 0) + (dragFrom?.height ?? 0) / 2
          } L ${drag.x} ${drag.y}`}
          stroke="rgb(var(--accent))"
          strokeDasharray="5 4"
          strokeWidth={1.5}
          fill="none"
        />
      ) : null}
    </svg>
  );
}
