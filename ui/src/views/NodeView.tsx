import React, { useCallback, useEffect, useId, useMemo, useRef, useState } from 'react';
import { BookOpen, FileCode2, LayoutGrid, Maximize2, Minus, Plus } from 'lucide-react';
import Badge from '../components/Badge';
import Button from '../components/Button';
import ChangeDiffPopover, { CHANGE_TONE_CLASS } from '../components/ChangeDiffPopover';
import { AnnotateTargetButton } from '../annotations/AnnotationsContext';
import {
  buildBoundaryView,
  buildNodeView,
  canvasGestureFor,
  type CanvasTool,
  clampZoom,
  fitCanvas,
  isLeafFunction,
  nodeKindLabel,
  nodeKindText,
  NODE_DEPTH,
  NODE_LIMIT,
  placePopover,
  zoomAtPoint,
  type Rect,
  type CanvasTransform,
  type NodeDirection,
} from './nodeViewModel';
import { layoutSchemaBlocks } from '../schemas/schema';
import { layoutDraftBlocks } from '../drafts/index';
import {
  downstreamIds,
  edgeLabelRevealed,
  isolationIds,
  layoutBlueprintSwimlanes,
} from '../blueprints/blueprintLayout';
import {
  kindLabel,
  linksForFn,
  linksForSchema,
  summarizeKinds,
} from '../schemas/schemaLinks';
import type { FnRecord, SchemaRecord, SchemaRelation } from '../types/index';
import { changeBadgeLabel, changeBadgeTone, changeSourceLabel } from '../blueprints/changeFeed';
import type { ChangeMark } from '../blueprints/changeFeed';
import RunStatus from './RunStatus';
import BoundaryPins from './BoundaryPins';
import SchemaLayer from './schema/SchemaLayer';
import DraftLayer from './drafts/DraftLayer';
import ModelsStrip from '../annotations/ModelsStrip';
import type { CanvasViewProps } from './props';

const CARD_W = 212;
const CARD_H = 68;
const COL_GAP = 68;
const ROW_GAP = 16;
const PAD = 24;
const ZOOM_STEP = 1.22;

interface TransientDrag {
  ids: string[];
  dx: number;
  dy: number;
}

interface MarqueeBox {
  x1: number;
  y1: number;
  x2: number;
  y2: number;
}

interface NodeCardProps {
  fn: FnRecord;
  selected: boolean;
  active: boolean;
  activeStepId: string | null;
  leaf: boolean;
  touched: Array<{ schemaId: string; name: string; kind: string }>;
  /** True when `app.highlight` named this node. */
  highlighted?: boolean;
  /** Live change mark for this function; absent when nothing changed. */
  change?: ChangeMark;
  onReviewChange?: (fnId: string) => void;
  onClearChanges?: () => void;
  onSelect: (fnId: string) => void;
  onStory: (fnId: string) => void;
  onHover: (fn: FnRecord) => void;
  onLeave: () => void;
}

/** One compact function block; details live in the hover preview. */
function NodeCard({
  fn,
  selected,
  active,
  activeStepId,
  leaf,
  touched,
  highlighted,
  change,
  onReviewChange,
  onClearChanges,
  onSelect,
  onStory,
  onHover,
  onLeave,
}: NodeCardProps) {
  const [changeOpen, setChangeOpen] = useState(false);
  const activeStep = activeStepId
    ? (fn.steps || []).find((step) => step.id === activeStepId) ?? null
    : null;
  const inputCount = (fn.parameters || []).length;
  const stepCount = (fn.steps || []).length;

  return (
    <div
      data-node-card
      data-node-fn={fn.id}
      data-highlighted={highlighted ? 'true' : undefined}
      className={`absolute border-2 bg-surface transition-colors ${
        selected ? 'border-accent' : 'border-line-strong hover:border-muted'
      } ${active ? 'ring-2 ring-accent/30' : ''} ${highlighted ? 'ring-2 ring-warn' : ''} ${
        change?.justUpdated ? 'change-pulse' : ''
      }`}
      style={{ width: CARD_W, height: CARD_H }}
      onMouseEnter={() => onHover(fn)}
      onMouseLeave={onLeave}
      onFocus={() => onHover(fn)}
      onBlur={onLeave}
    >
      <button
        type="button"
        onClick={() => onSelect(fn.id)}
        onDoubleClick={() => {
          if (leaf) onStory(fn.id);
        }}
        title={`${fn.name} · click to select${leaf ? ' · double-click for Story' : ''}`}
        className="flex h-full w-full flex-col justify-center gap-1.5 p-2 pr-7 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
      >
        <span className="flex min-w-0 items-center gap-1.5">
          <span className="truncate font-mono text-[12px] font-semibold text-ink">
            {fn.name}()
          </span>
          <span className="shrink-0 border border-line px-1 py-0.5 font-mono text-[8.5px] uppercase tracking-[0.1em] text-faint">
            {nodeKindLabel(fn)}
          </span>
          {change ? (
            <span
              data-change-kind={change.kind}
              role="button"
              tabIndex={-1}
              title={`${changeBadgeLabel(change)} · ${changeSourceLabel(change.source)}`}
              onPointerDown={(event) => event.stopPropagation()}
              onClick={(event) => {
                event.stopPropagation();
                // The hover preview would sit on top of the diff panel.
                onLeave();
                setChangeOpen((value) => !value);
              }}
              onDoubleClick={(event) => event.stopPropagation()}
              className={`ml-auto inline-flex shrink-0 items-center gap-1 border px-1 py-0.5 font-mono text-[8px] uppercase tracking-[0.08em] ${
                CHANGE_TONE_CLASS[changeBadgeTone(change)]
              }`}
            >
              {changeBadgeLabel(change)}
              <span className="opacity-70">{changeSourceLabel(change.source)}</span>
            </span>
          ) : null}
        </span>
        <span className="flex min-w-0 items-center gap-1.5 font-mono text-[9.5px] text-faint">
          <span>{inputCount} in</span>
          <span aria-hidden="true">·</span>
          <span>{stepCount} steps</span>
          {activeStep ? (
            <>
              <span aria-hidden="true">·</span>
              <span className="truncate text-accent">{activeStep.id}</span>
            </>
          ) : null}
        </span>
        {touched.length ? (
          <span
            data-fn-link={fn.id}
            className="flex min-w-0 items-center gap-1 overflow-hidden font-mono text-[8px]"
          >
            {touched.slice(0, 2).map((entry) => (
              <span
                key={entry.schemaId}
                className="flex min-w-0 items-center gap-0.5 border border-line px-1 py-0.5"
              >
                <span className="truncate text-ink/80">{entry.name}</span>
                <span className="shrink-0 uppercase tracking-[0.08em] text-accent">
                  {kindLabel(entry.kind)}
                </span>
              </span>
            ))}
            {touched.length > 2 ? (
              <span className="shrink-0 text-faint">+{touched.length - 2}</span>
            ) : null}
          </span>
        ) : null}
      </button>
      <AnnotateTargetButton
        targetKind="function"
        targetId={fn.id}
        targetName={fn.name}
        className="absolute bottom-1 right-1 z-10"
      />
      <button
        type="button"
        onClick={(event) => {
          event.stopPropagation();
          onStory(fn.id);
        }}
        title={`Open ${fn.name} in Story`}
        aria-label={`Open ${fn.name} in Story`}
        className="absolute right-1 top-1 grid h-5 w-5 place-items-center border border-transparent text-faint transition-colors hover:border-line hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
      >
        <BookOpen className="h-3 w-3" aria-hidden="true" />
      </button>
      {change && changeOpen ? (
        <div
          className="absolute right-0 top-full z-30 mt-1"
          onPointerDown={(event) => event.stopPropagation()}
        >
          <ChangeDiffPopover
            mark={change}
            onReview={() => onReviewChange?.(fn.id)}
            onClearAll={() => onClearChanges?.()}
            onClose={() => setChangeOpen(false)}
          />
        </div>
      ) : null}
    </div>
  );
}

/** Live-sync change feed threaded from App; optional so the canvas stays standalone. */
interface ChangeFeedProps {
  changes?: Map<string, ChangeMark>;
  onReviewChange?: (functionId: string) => void;
  onClearChanges?: () => void;
}

/** Node canvas: schema blocks plus anchored reachability as compact blocks and edges. */
export default function NodeView({
  graph,
  scope,
  fn,
  highlight,
  boundary,
  onBoundaryFocus,
  run,
  onSelect,
  onOpenStory,
  nodeDirection,
  onNodeDirectionChange,
  schemas,
  schemaEnabled,
  schemaLinks = [],
  schemaSeverities = {},
  schemaPositions,
  schemaSizes,
  schemaSelectedIds,
  onSelectSchema,
  onOpenSchema,
  onFocusSchema,
  onMoveSchemas,
  onResizeSchemas,
  onAddSchema,
  onAddRelation,
  onUpdateRelation,
  onRerouteRelation,
  onRemoveRelation,
  onWarning,
  drafts,
  draftSeverities = {},
  draftPositions,
  draftSizes,
  draftSelectedIds,
  onSelectDraft,
  onOpenDraft,
  onFocusDraft,
  onMoveDrafts,
  onResizeDrafts,
  onAddDraft,
  generatedFnIds = [],
  onGenerateCode,
  onAddDraftEdge,
  onUpdateDraftEdge,
  onRemoveDraftEdge,
  onMarqueeSelect,
  onClearSelection,
  changes,
  onReviewChange,
  onClearChanges,
}: CanvasViewProps & ChangeFeedProps) {
  const direction = nodeDirection;
  const [transform, setTransform] = useState<CanvasTransform>({ zoom: 1, x: 0, y: 0 });
  const [viewportSize, setViewportSize] = useState({ width: 0, height: 0 });
  const [dragging, setDragging] = useState(false);
  const [spaceHeld, setSpaceHeld] = useState(false);
  /** Persistent canvas tool: select draws a marquee, hand pans anywhere. */
  const [tool, setTool] = useState<CanvasTool>('select');
  const [hover, setHover] = useState<{ fn: FnRecord; rect: Rect } | null>(null);
  const [focusIds, setFocusIds] = useState<string[]>([]);
  const [transient, setTransient] = useState<TransientDrag | null>(null);
  const [marquee, setMarquee] = useState<MarqueeBox | null>(null);
  const viewportRef = useRef<HTMLDivElement>(null);
  const dragRef = useRef<{ startX: number; startY: number; x: number; y: number } | null>(null);
  const transientRef = useRef<TransientDrag | null>(null);
  const transientFrame = useRef<number | null>(null);
  const marqueeRef = useRef<{
    startX: number;
    startY: number;
    x1: number;
    y1: number;
    x2: number;
    y2: number;
    moved: boolean;
  } | null>(null);
  const spaceRef = useRef(false);
  const userAdjusted = useRef(false);
  const lastFitKey = useRef('');
  const closeTimer = useRef<number | null>(null);
  const pinchRef = useRef<{
    distance: number;
    transform: CanvasTransform;
    centerX: number;
    centerY: number;
  } | null>(null);
  const markerId = useId().replace(/:/g, '');
  const boundaryActive =
    Boolean(boundary) && boundary?.level !== 'project' && (boundary?.functions.length ?? 0) > 0;
  // A boundary canvas is about internal call structure; the data model would
  // dominate the fit and shrink the functions into unreadable slivers.
  const visibleSchemas = boundaryActive ? [] : schemas;
  const visibleDrafts = boundaryActive ? [] : drafts;
  const swimlanes = useMemo(
    () => layoutBlueprintSwimlanes(visibleDrafts, visibleSchemas),
    [visibleDrafts, visibleSchemas]
  );
  const savedSchemasComplete = visibleSchemas.every((schema) => Boolean(schemaPositions[schema.id]));
  const savedDraftsComplete = visibleDrafts.every((draft) => Boolean(draftPositions[draft.id]));
  // Any missing coordinate means the scope was never arranged by hand; use the
  // deterministic swimlanes for every block so saved and computed cards never mix.
  const usesSwimlanes =
    (visibleDrafts.length > 0 || visibleSchemas.length > 0) &&
    (!savedSchemasComplete || !savedDraftsComplete);
  const schemaLayout = useMemo(
    () =>
      layoutSchemaBlocks(
        visibleSchemas,
        usesSwimlanes ? swimlanes.schemaPositions : schemaPositions,
        schemaSizes
      ),
    [visibleSchemas, usesSwimlanes, swimlanes.schemaPositions, schemaPositions, schemaSizes]
  );
  const draftLayout = useMemo(
    () =>
      layoutDraftBlocks(
        visibleDrafts,
        usesSwimlanes ? swimlanes.draftPositions : draftPositions,
        draftSizes
      ),
    [visibleDrafts, usesSwimlanes, swimlanes.draftPositions, draftPositions, draftSizes]
  );
  const hasSchemas = visibleSchemas.length > 0;
  const hasDrafts = visibleDrafts.length > 0;
  const schemaNames = useMemo(
    () => new Map(schemas.map((schema) => [schema.id, schema.name])),
    [schemas]
  );
  const touchedFor = useCallback(
    (fnId: string) =>
      linksForFn(schemaLinks, fnId).map((link) => ({
        schemaId: link.schemaId,
        name: schemaNames.get(link.schemaId) ?? link.schemaId,
        kind: link.kind,
      })),
    [schemaLinks, schemaNames]
  );
  // Draft and schema coordinates share one absolute scene space. Saved positions
  // from the earlier offset-origin layout remain valid cards; Auto-Arrange fixes
  // their spacing in one action.
  const draftOrigin = { x: 0, y: 0 };
  const blueprintHeight = usesSwimlanes
    ? swimlanes.height
    : Math.max(schemaLayout.height, hasDrafts ? draftLayout.height : 0);
  const view = useMemo(
    () =>
      boundaryActive && boundary
        ? buildBoundaryView(graph, boundary)
        : fn
          ? buildNodeView(graph, fn.id, direction)
          : { rootId: '', direction, nodes: [], edges: [], layers: [], truncated: false },
    [graph, fn, direction, boundaryActive, boundary]
  );
  const showGraph = Boolean(fn) || boundaryActive;
  if (!showGraph && !hasSchemas && !hasDrafts) return null;

  const maxDepth = view.layers.length ? view.layers[view.layers.length - 1].depth : 0;
  const maxRows = Math.max(1, ...view.layers.map((layer) => layer.nodes.length));
  const layoutDirection = boundaryActive ? 'forward' : direction;
  const positions = new Map<string, { x: number; y: number }>();
  for (const layer of view.layers) {
    const column = layoutDirection === 'forward' ? layer.depth : maxDepth - layer.depth;
    const offset = ((maxRows - layer.nodes.length) * (CARD_H + ROW_GAP)) / 2;
    layer.nodes.forEach((node, index) => {
      positions.set(node.id, {
        x: PAD + column * (CARD_W + COL_GAP),
        y: blueprintHeight + PAD + offset + index * (CARD_H + ROW_GAP),
      });
    });
  }
  const functionWidth =
    view.nodes.length > 0 ? PAD * 2 + (maxDepth + 1) * CARD_W + maxDepth * COL_GAP : 0;
  const functionHeight =
    view.nodes.length > 0 ? PAD * 2 + maxRows * CARD_H + (maxRows - 1) * ROW_GAP : 0;
  const width = Math.max(
    schemaLayout.width,
    usesSwimlanes ? swimlanes.width : 0,
    functionWidth,
    hasDrafts ? draftOrigin.x + draftLayout.width : 0
  );
  const height = Math.max(
    blueprintHeight + functionHeight,
    hasDrafts ? draftOrigin.y + draftLayout.height : 0
  );

  const screenRects = new Map<string, Rect>();
  for (const [id, position] of positions) {
    screenRects.set(id, {
      left: position.x * transform.zoom + transform.x,
      top: position.y * transform.zoom + transform.y,
      width: CARD_W * transform.zoom,
      height: CARD_H * transform.zoom,
    });
  }

  const activeStepId =
    fn && run && run.fnId === fn.id && run.phase === 'revealing'
      ? run.stepIds[run.stepIndex] ?? null
      : null;
  const activeStep =
    fn && activeStepId
      ? (fn.steps || []).find((step) => step.id === activeStepId) ?? null
      : null;
  const activeEdgeKey = fn && activeStep ? `${fn.id}:${activeStep.id}` : null;
  const highlightedNodes = new Set(highlight?.nodeIds ?? []);
  const highlightedEdges = new Set(highlight?.edgeIds ?? []);
  const activeFocusIds = focusIds.length
    ? focusIds
    : [...schemaSelectedIds, ...draftSelectedIds];
  const isolation = useMemo(
    () => isolationIds(activeFocusIds, drafts, schemas),
    [activeFocusIds, drafts, schemas]
  );
  const dimmedIds = useMemo(() => {
    if (!activeFocusIds.length) return new Set<string>();
    const all = new Set<string>([
      ...drafts.map((draft) => draft.id),
      ...schemas.map((schema) => schema.id),
    ]);
    return new Set([...all].filter((id) => !isolation.has(id)));
  }, [activeFocusIds, drafts, schemas, isolation]);

  const fit = useCallback(() => {
    userAdjusted.current = false;
    setTransform(fitCanvas(viewportSize.width, viewportSize.height, width, height));
  }, [viewportSize.height, viewportSize.width, width, height]);

  const markAdjusted = useCallback(() => {
    userAdjusted.current = true;
  }, []);

  const focusBlock = useCallback((id: string | null) => {
    setFocusIds(id ? [id] : []);
  }, []);

  const focusEdge = useCallback((from: string | null, to: string | null) => {
    setFocusIds(from && to ? [from, to] : []);
  }, []);

  /** Persist every computed card so a manual drag cannot snap back to auto-layout. */
  const persistLayout = useCallback(
    (
      moved: Map<string, { x: number; y: number }> = new Map()
    ) => {
      const schemaNext: Record<string, { x: number; y: number }> = {};
      for (const schema of visibleSchemas) {
        const base = schemaLayout.positions.get(schema.id);
        if (!base) continue;
        const shift = moved.get(schema.id);
        schemaNext[schema.id] = shift
          ? { x: Math.round(shift.x), y: Math.round(shift.y) }
          : { x: Math.round(base.x), y: Math.round(base.y) };
      }
      const draftNext: Record<string, { x: number; y: number }> = {};
      for (const draft of visibleDrafts) {
        const base = draftLayout.positions.get(draft.id);
        if (!base) continue;
        const shift = moved.get(draft.id);
        draftNext[draft.id] = shift
          ? { x: Math.round(shift.x), y: Math.round(shift.y) }
          : { x: Math.round(base.x), y: Math.round(base.y) };
      }
      if (Object.keys(schemaNext).length) onMoveSchemas(schemaNext);
      if (Object.keys(draftNext).length) onMoveDrafts(draftNext);
      setTransient(null);
      transientRef.current = null;
    },
    [visibleSchemas, visibleDrafts, schemaLayout.positions, draftLayout.positions, onMoveSchemas, onMoveDrafts]
  );

  const arrange = useCallback(() => {
    const schemaNext: Record<string, { x: number; y: number }> = {};
    for (const [id, position] of Object.entries(swimlanes.schemaPositions)) {
      schemaNext[id] = { x: position.x, y: position.y };
    }
    const draftNext: Record<string, { x: number; y: number }> = {};
    for (const [id, position] of Object.entries(swimlanes.draftPositions)) {
      draftNext[id] = { x: position.x, y: position.y };
    }
    if (Object.keys(schemaNext).length) onMoveSchemas(schemaNext);
    if (Object.keys(draftNext).length) onMoveDrafts(draftNext);
    setFocusIds([]);
    setTransient(null);
    transientRef.current = null;
    userAdjusted.current = false;
    window.requestAnimationFrame(() => fit());
  }, [swimlanes, onMoveSchemas, onMoveDrafts, fit]);

  /** Coalesce every pointer move to one paint; both layers read the same offsets. */
  const updateTransient = useCallback((ids: string[], dx: number, dy: number) => {
    transientRef.current = { ids, dx, dy };
    if (transientFrame.current !== null) return;
    transientFrame.current = window.requestAnimationFrame(() => {
      transientFrame.current = null;
      setTransient(transientRef.current);
    });
  }, []);

  const commitTransient = useCallback(
    (ids: string[], dx: number, dy: number) => {
      if (transientFrame.current !== null) {
        window.cancelAnimationFrame(transientFrame.current);
        transientFrame.current = null;
      }
      const moved = new Map<string, { x: number; y: number }>();
      for (const id of ids) {
        const schema = schemaLayout.positions.get(id);
        if (schema) {
          moved.set(id, { x: schema.x + dx, y: schema.y + dy });
          continue;
        }
        const draft = draftLayout.positions.get(id);
        if (draft) moved.set(id, { x: draft.x + dx, y: draft.y + dy });
      }
      persistLayout(moved);
    },
    [schemaLayout.positions, draftLayout.positions, persistLayout]
  );

  const expandSubtree = useCallback(
    (id: string) => [...downstreamIds([id], drafts, schemas)],
    [drafts, schemas]
  );

  const cancelClose = useCallback(() => {
    if (closeTimer.current !== null) {
      window.clearTimeout(closeTimer.current);
      closeTimer.current = null;
    }
  }, []);

  const scheduleClose = useCallback(() => {
    cancelClose();
    closeTimer.current = window.setTimeout(() => {
      closeTimer.current = null;
      setHover(null);
    }, 180);
  }, [cancelClose]);

  useEffect(() => cancelClose, [cancelClose]);
  useEffect(() => {
    setHover(null);
  }, [direction, view.rootId]);

  useEffect(() => {
    const element = viewportRef.current;
    if (!element) return;
    const update = () =>
      setViewportSize({ width: element.clientWidth, height: element.clientHeight });
    update();
    const observer = new ResizeObserver(update);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  // Re-fit when the anchor or direction changes, and on a container resize until
  // the user takes over with a wheel/drag. A manual view is never reset underneath them.
  useEffect(() => {
    if (viewportSize.width <= 0 || viewportSize.height <= 0) return;
    const key = `${view.rootId}:${direction}:${hasSchemas ? 'schema' : 'plain'}`;
    if (lastFitKey.current !== key) {
      lastFitKey.current = key;
      userAdjusted.current = false;
    }
    if (!userAdjusted.current) {
      setTransform(fitCanvas(viewportSize.width, viewportSize.height, width, height));
    }
  }, [view.rootId, direction, hasSchemas, viewportSize.width, viewportSize.height, width, height]);

  useEffect(() => {
    const element = viewportRef.current;
    if (!element) return;
    const onWheel = (event: WheelEvent) => {
      const target = event.target as HTMLElement;
      if (target.closest('[data-node-popover]')) return;
      event.preventDefault();
      setHover(null);
      userAdjusted.current = true;
      const rect = element.getBoundingClientRect();
      setTransform((current) =>
        zoomAtPoint(
          current,
          current.zoom * Math.exp(-event.deltaY * 0.0015),
          event.clientX - rect.left,
          event.clientY - rect.top
        )
      );
    };
    element.addEventListener('wheel', onWheel, { passive: false });
    return () => element.removeEventListener('wheel', onWheel);
  }, []);

  const zoomBy = (factor: number) => {
    const element = viewportRef.current;
    if (!element) return;
    const rect = element.getBoundingClientRect();
    setHover(null);
    userAdjusted.current = true;
    setTransform((current) =>
      zoomAtPoint(current, current.zoom * factor, rect.width / 2, rect.height / 2)
    );
  };

  const scenePoint = (clientX: number, clientY: number) => {
    const rect = viewportRef.current?.getBoundingClientRect();
    if (!rect) return { x: 0, y: 0 };
    return {
      x: (clientX - rect.left - transform.x) / transform.zoom,
      y: (clientY - rect.top - transform.y) / transform.zoom,
    };
  };

  // Space is the pan modifier, so it must work before the first pointer down.
  // The same listener owns the single-key canvas tools; typing targets and the
  // assistant composer are excluded so a shortcut never eats a keystroke.
  useEffect(() => {
    const typing = (target: EventTarget | null) => {
      const element = target as HTMLElement | null;
      if (!element) return false;
      const tag = element.tagName.toLowerCase();
      return (
        tag === 'input' ||
        tag === 'textarea' ||
        tag === 'select' ||
        element.isContentEditable ||
        Boolean(element.closest('#fnscope-assistant-panel, [data-assistant-composer]'))
      );
    };
    const down = (event: KeyboardEvent) => {
      if (typing(event.target)) return;
      if (event.code === 'Space') {
        event.preventDefault();
        spaceRef.current = true;
        setSpaceHeld(true);
        return;
      }
      if (event.ctrlKey || event.metaKey) {
        if (event.key === '0') {
          event.preventDefault();
          const element = viewportRef.current;
          if (!element) return;
          const rect = element.getBoundingClientRect();
          setHover(null);
          userAdjusted.current = true;
          setTransform((current) =>
            zoomAtPoint(current, 1, rect.width / 2, rect.height / 2)
          );
        }
        return;
      }
      if (event.altKey) return;
      const key = event.key.toLowerCase();
      if (key === 'v') {
        setTool('select');
      } else if (key === 'h' || key === 's') {
        setTool('hand');
      } else if (key === 'f') {
        fit();
      } else if (key === 'escape') {
        setFocusIds([]);
        setTool('select');
      }
    };
    const up = (event: KeyboardEvent) => {
      if (event.code !== 'Space') return;
      spaceRef.current = false;
      setSpaceHeld(false);
    };
    window.addEventListener('keydown', down);
    window.addEventListener('keyup', up);
    return () => {
      window.removeEventListener('keydown', down);
      window.removeEventListener('keyup', up);
    };
  }, [fit]);

  const onPointerDown = (event: React.PointerEvent<HTMLDivElement>) => {
    const target = event.target as HTMLElement;
    const insideCanvas = target instanceof Node && event.currentTarget.contains(target);
    // Controls own their click in every tool; cards yield to the hand tool.
    const controls = Boolean(
      target.closest('[data-node-popover]') ||
        target.closest('[data-zoom-controls]') ||
        target.closest('[data-canvas-toolbar]')
    );
    const interactive = Boolean(
      target.closest('[data-node-card]') ||
        target.closest('[data-schema-card]') ||
        target.closest('[data-draft-card]') ||
        // A wire's hit area is a real SVG path; it owns its click, not a marquee.
        target.tagName.toLowerCase() === 'path' ||
        target.tagName.toLowerCase() === 'text'
    );
    const gesture = canvasGestureFor({
      insideCanvas,
      interactive,
      controls,
      button: event.button,
      space: spaceRef.current,
      tool,
    });
    if (gesture === 'none') return;
    if (gesture === 'pan') {
      dragRef.current = {
        startX: event.clientX,
        startY: event.clientY,
        x: transform.x,
        y: transform.y,
      };
      userAdjusted.current = true;
      setDragging(true);
      setHover(null);
      event.currentTarget.setPointerCapture(event.pointerId);
      return;
    }
    const point = scenePoint(event.clientX, event.clientY);
    marqueeRef.current = {
      startX: event.clientX,
      startY: event.clientY,
      x1: point.x,
      y1: point.y,
      x2: point.x,
      y2: point.y,
      moved: false,
    };
    setMarquee({ x1: point.x, y1: point.y, x2: point.x, y2: point.y });
    setHover(null);
    setFocusIds([]);
    event.currentTarget.setPointerCapture(event.pointerId);
  };

  const onPointerMove = (event: React.PointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current;
    if (drag) {
      setTransform((current) => ({
        ...current,
        x: drag.x + event.clientX - drag.startX,
        y: drag.y + event.clientY - drag.startY,
      }));
      return;
    }
    const box = marqueeRef.current;
    if (!box) return;
    const point = scenePoint(event.clientX, event.clientY);
    box.x2 = point.x;
    box.y2 = point.y;
    box.moved =
      box.moved ||
      Math.hypot(event.clientX - box.startX, event.clientY - box.startY) > 3;
    setMarquee({ x1: box.x1, y1: box.y1, x2: box.x2, y2: box.y2 });
  };

  const stopDrag = (event: React.PointerEvent<HTMLDivElement>) => {
    if (dragRef.current) {
      dragRef.current = null;
      setDragging(false);
    }
    const box = marqueeRef.current;
    if (box) {
      marqueeRef.current = null;
      setMarquee(null);
      if (box.moved) {
        const left = Math.min(box.x1, box.x2);
        const right = Math.max(box.x1, box.x2);
        const top = Math.min(box.y1, box.y2);
        const bottom = Math.max(box.y1, box.y2);
        const touches = (
          position: { x: number; y: number; width: number; height: number },
          offsetX = 0
        ) =>
          position.x + offsetX < right &&
          position.x + offsetX + position.width > left &&
          position.y < bottom &&
          position.y + position.height > top;
        const schemaIds = visibleSchemas
          .filter((schema) => {
            const position = schemaLayout.positions.get(schema.id);
            return position ? touches(position) : false;
          })
          .map((schema) => schema.id);
        const draftIds = visibleDrafts
          .filter((draft) => {
            const position = draftLayout.positions.get(draft.id);
            return position ? touches(position, draftOrigin.x) : false;
          })
          .map((draft) => draft.id);
        if (onMarqueeSelect) {
          onMarqueeSelect(schemaIds, draftIds);
        } else if (schemaIds.length) {
          onSelectSchema(schemaIds[0], false);
        } else if (draftIds.length) {
          onSelectDraft(draftIds[0], false);
        }
      } else {
        onClearSelection?.();
      }
    }
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
  };

  const onTouchStart = (event: React.TouchEvent<HTMLDivElement>) => {
    if (event.touches.length !== 2) return;
    const target = event.target as HTMLElement;
    if (!(target instanceof Node) || !event.currentTarget.contains(target)) return;
    const element = viewportRef.current;
    if (!element) return;
    const rect = element.getBoundingClientRect();
    const [a, b] = [event.touches[0], event.touches[1]];
    pinchRef.current = {
      distance: Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY),
      transform,
      centerX: (a.clientX + b.clientX) / 2 - rect.left,
      centerY: (a.clientY + b.clientY) / 2 - rect.top,
    };
    userAdjusted.current = true;
    setHover(null);
  };

  const onTouchMove = (event: React.TouchEvent<HTMLDivElement>) => {
    const pinch = pinchRef.current;
    if (!pinch || event.touches.length !== 2) return;
    event.preventDefault();
    const [a, b] = [event.touches[0], event.touches[1]];
    const distance = Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY);
    if (pinch.distance <= 0) return;
    setTransform(
      zoomAtPoint(
        pinch.transform,
        pinch.transform.zoom * (distance / pinch.distance),
        pinch.centerX,
        pinch.centerY
      )
    );
  };

  const onTouchEnd = () => {
    pinchRef.current = null;
  };

  const handleHover = (hovered: FnRecord) => {
    const rect = screenRects.get(hovered.id);
    if (!rect) return;
    cancelClose();
    setHover({ fn: hovered, rect });
  };

  const zoomControlRect: Rect = {
    left: Math.max(0, viewportSize.width - 154),
    top: Math.max(0, viewportSize.height - 48),
    width: 146,
    height: 40,
  };
  const tooltip =
    hover && viewportSize.width > 0 && viewportSize.height > 0
      ? placePopover(
          hover.rect,
          [...screenRects.values(), zoomControlRect],
          viewportSize.width,
          viewportSize.height
        )
      : { left: 0, top: 0 };

  return (
    <div className="flex h-full min-h-0 w-full flex-col px-5 py-4 sm:px-7">
      <div className="flex shrink-0 flex-wrap items-end justify-between gap-3">
        <div>
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-[12px] font-semibold uppercase tracking-[0.14em] text-muted">
              Node view
            </span>
            <Badge tone="neutral">
              {boundaryActive && boundary
                ? `${boundary.level} boundary`
                : fn
                  ? direction === 'forward'
                    ? 'Downstream'
                    : 'Callers'
                  : 'Data model'}
            </Badge>
            {fn ? <RunStatus run={run} fn={fn} /> : null}
          </div>
          <div className="mt-1 font-mono text-[18px] text-ink">
            {boundaryActive && boundary
              ? boundary.name
              : fn
                ? `${fn.name}()`
                : 'Data model'}
          </div>
          <p className="mt-1 font-mono text-[11.5px] text-faint">
            {boundaryActive && boundary ? (
              <>
                {boundary.level} boundary {'\u00b7'} {view.nodes.length} internal nodes {'\u00b7'}{' '}
                {view.edges.length} edges {'\u00b7'} {'\u2190'} {boundary.inbound.length} in{' '}
                {'\u00b7'} {'\u2192'} {boundary.outbound.length} out
                {hasSchemas ? ` \u00b7 ${schemas.length} schemas` : ''}
                {hasDrafts ? ` \u00b7 ${drafts.length} drafts` : ''}
              </>
            ) : fn ? (
              <>
                Anchored on {fn.id} · {view.nodes.length} blocks · {view.edges.length} edges ·
                depth {NODE_DEPTH} · max {NODE_LIMIT}
                {hasSchemas ? ` · ${schemas.length} schemas` : ''}
                {hasDrafts ? ` · ${drafts.length} draft${drafts.length === 1 ? '' : 's'}` : ''}
              </>
            ) : (
              <>
                {schemas.length} schemas · {schemaLayout.wires.length} relation
                {schemaLayout.wires.length === 1 ? '' : 's'} · {graph.functions.length} functions
                {hasDrafts ? ` · ${drafts.length} draft${drafts.length === 1 ? '' : 's'}` : ''}
              </>
            )}
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {schemaEnabled && !boundaryActive ? (
            <>
              <Button size="sm" variant="secondary" onClick={onAddSchema} className="whitespace-nowrap">
                <Plus className="h-3.5 w-3.5" aria-hidden="true" />
                Add Schema
              </Button>
              <Button size="sm" variant="secondary" onClick={onAddDraft} className="whitespace-nowrap">
                <Plus className="h-3.5 w-3.5" aria-hidden="true" />
                Add Draft
              </Button>
              {hasSchemas || hasDrafts ? (
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={arrange}
                  title="Recompute the left-to-right swimlanes and persist them"
                  data-auto-arrange
                  className="whitespace-nowrap"
                >
                  <LayoutGrid className="h-3.5 w-3.5" aria-hidden="true" />
                  Auto-Arrange
                </Button>
              ) : null}
              {onGenerateCode ? (
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={onGenerateCode}
                  data-generate-button
                  className="whitespace-nowrap"
                >
                  <FileCode2 className="h-3.5 w-3.5" aria-hidden="true" />
                  Generate Code
                </Button>
              ) : null}
            </>
          ) : null}
          {fn && !boundaryActive ? (
            <>
              <span className="text-[10.5px] uppercase tracking-[0.12em] text-faint">
                Direction
              </span>
              <div
                role="group"
                aria-label="Reachability direction"
                className="inline-flex rounded-none border border-line-strong bg-bg p-0.5"
              >
                <button
                  type="button"
                  aria-pressed={direction === 'forward'}
                  onClick={() => onNodeDirectionChange('forward')}
                  className={`rounded-none px-2.5 py-1 text-[11.5px] transition-colors ${
                    direction === 'forward' ? 'bg-active text-ink' : 'text-muted hover:text-ink'
                  }`}
                >
                  Downstream
                </button>
                <button
                  type="button"
                  aria-pressed={direction === 'backward'}
                  onClick={() => onNodeDirectionChange('backward')}
                  className={`rounded-none px-2.5 py-1 text-[11.5px] transition-colors ${
                    direction === 'backward' ? 'bg-active text-ink' : 'text-muted hover:text-ink'
                  }`}
                >
                  Callers
                </button>
              </div>
            </>
          ) : null}
        </div>
      </div>

      <ModelsStrip scope={scope} />

      {showGraph && view.truncated ? (
        <p className="mt-2 shrink-0 border border-warn/35 bg-warn/10 px-2 py-1 text-[11.5px] text-warn">
          {boundaryActive
            ? `Showing the first ${NODE_LIMIT} internal functions in this boundary. Zoom in to see the rest.`
            : `Showing the first ${NODE_LIMIT} reachable functions or ${NODE_DEPTH} hops. Narrow the selection to see the rest.`}
        </p>
      ) : null}

      <div
        ref={viewportRef}
        data-node-canvas
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={stopDrag}
        onPointerCancel={stopDrag}
        onTouchStart={onTouchStart}
        onTouchMove={onTouchMove}
        onTouchEnd={onTouchEnd}
        className={`relative mt-3 min-h-0 flex-1 overflow-hidden border border-line bg-bg ${
          dragging
            ? 'cursor-grabbing'
            : tool === 'hand' || spaceHeld
              ? 'cursor-grab'
              : 'cursor-default'
        }`}
        style={{
          touchAction: 'none',
          backgroundImage: 'radial-gradient(rgb(var(--line-strong) / 0.5) 1px, transparent 1px)',
          backgroundSize: `${24 * transform.zoom}px ${24 * transform.zoom}px`,
          backgroundPosition: `${transform.x}px ${transform.y}px`,
        }}
      >
        <div
          className="absolute left-0 top-0 origin-top-left"
          style={{
            width,
            height,
            transform: `translate(${transform.x}px, ${transform.y}px) scale(${transform.zoom})`,
          }}
        >
          {hasSchemas ? (
            <>
              <SchemaLayer
                schemas={schemas}
                severities={schemaSeverities}
                layout={schemaLayout}
                selectedIds={schemaSelectedIds}
                zoom={transform.zoom}
                focusIds={activeFocusIds}
                dimmedIds={dimmedIds}
                transient={transient}
                expandSubtree={expandSubtree}
                onGroupDrag={updateTransient}
                onGroupDragEnd={commitTransient}
                onHoverBlock={focusBlock}
                onHoverEdge={focusEdge}
                onFocusSchema={onFocusSchema}
                onSelectSchema={onSelectSchema}
                onOpenSchema={onOpenSchema}
                onMoveSchemas={onMoveSchemas}
                onResizeSchema={onResizeSchemas}
                onManualAdjust={markAdjusted}
                onAddRelation={onAddRelation}
                onUpdateRelation={onUpdateRelation}
                onRerouteRelation={onRerouteRelation}
                onRemoveRelation={onRemoveRelation}
                onWarning={onWarning}
              />
            </>
          ) : null}

          {schemaLinks.length
            ? visibleSchemas.map((schema) => {
                const position = schemaLayout.positions.get(schema.id);
                const kinds = summarizeKinds(linksForSchema(schemaLinks, schema.id));
                if (!position || !kinds) return null;
                return (
                  <div
                    key={`schema-link-${schema.id}`}
                    data-schema-link={schema.id}
                    className="pointer-events-none absolute z-10 border border-accent/40 bg-panel/95 px-1 py-0.5 font-mono text-[8px] uppercase tracking-[0.08em] text-accent"
                    style={{
                      left: position.x + 5,
                      top: position.y + position.height - 15,
                      maxWidth: Math.max(60, position.width - 10),
                    }}
                  >
                    <span className="block truncate">{kinds}</span>
                  </div>
                );
              })
            : null}

          {hasDrafts ? (
            <DraftLayer
              drafts={drafts}
              severities={draftSeverities}
              layout={draftLayout}
              selectedIds={draftSelectedIds}
              generatedFnIds={generatedFnIds}
              zoom={transform.zoom}
              schemas={schemas}
              schemaLayout={schemaLayout}
              origin={draftOrigin}
              focusIds={activeFocusIds}
              dimmedIds={dimmedIds}
              transient={transient}
              expandSubtree={expandSubtree}
              onGroupDrag={updateTransient}
              onGroupDragEnd={commitTransient}
              onHoverBlock={focusBlock}
              onHoverEdge={focusEdge}
              onFocusDraft={onFocusDraft}
              onSelectDraft={onSelectDraft}
              onOpenDraft={onOpenDraft}
              onMoveDrafts={onMoveDrafts}
              onResizeDraft={onResizeDrafts}
              onAddDraftEdge={onAddDraftEdge}
              onUpdateDraftEdge={onUpdateDraftEdge}
              onRemoveDraftEdge={onRemoveDraftEdge}
              onWarning={onWarning}
              onManualAdjust={markAdjusted}
            />
          ) : null}

          {showGraph ? (
            <>
          <svg
            className="pointer-events-none absolute inset-0"
            width={width}
            height={height}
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
                <path d="M 0 0 L 8 4 L 0 8 z" fill="context-stroke" />
              </marker>
            </defs>
            {view.edges.map((edge) => {
              const from = positions.get(edge.from);
              const to = positions.get(edge.to);
              if (!from || !to) return null;
              const x1 = from.x + CARD_W;
              const y1 = from.y + CARD_H / 2;
              const x2 = to.x;
              const y2 = to.y + CARD_H / 2;
              const active = activeEdgeKey === `${edge.fnId}:${edge.stepId}`;
              const edgeKey = `${edge.fnId}:${edge.stepId}`;
              const highlighted =
                highlightedEdges.has(edgeKey) ||
                highlightedEdges.has(`${edge.from}->${edge.to}`);
              const path = `M ${x1} ${y1} C ${x1 + 42} ${y1}, ${x2 - 42} ${y2}, ${x2} ${y2}`;
              return (
                <g
                  key={`${edge.from}\u0000${edge.to}\u0000${edge.stepId}`}
                  data-highlighted={highlighted ? 'true' : undefined}
                  className={
                    highlighted
                      ? 'text-warn'
                      : active
                        ? 'text-accent'
                        : 'text-line-strong'
                  }
                >
                  <path
                    d={path}
                    fill="none"
                    stroke="currentColor"
                    strokeWidth={highlighted ? 3 : active ? 2.5 : 1.4}
                    markerEnd={`url(#${markerId})`}
                  />
                  <text
                    x={(x1 + x2) / 2}
                    y={(y1 + y2) / 2 - 5}
                    textAnchor="middle"
                    fill="currentColor"
                    fontSize="9"
                    fontFamily="var(--font-mono)"
                    opacity={active ? 1 : 0.65}
                  >
                    {edge.stepId}
                  </text>
                </g>
              );
            })}
          </svg>

          {view.nodes.map((node) => {
            const position = positions.get(node.id);
            if (!position) return null;
            return (
              <div
                key={node.id}
                className="absolute"
                style={{ left: position.x, top: position.y }}
              >
                <NodeCard
                  fn={node}
                  selected={node.id === fn?.id}
                  active={Boolean(
                    run &&
                      run.fnId === node.id &&
                      (run.phase === 'running' || run.phase === 'revealing')
                  )}
                  activeStepId={run && run.fnId === node.id ? activeStepId : null}
                  leaf={isLeafFunction(node)}
                  touched={touchedFor(node.id)}
                  highlighted={highlightedNodes.has(node.id)}
                  change={changes?.get(node.id)}
                  onReviewChange={onReviewChange}
                  onClearChanges={onClearChanges}
                  onSelect={onSelect}
                  onStory={onOpenStory}
                  onHover={handleHover}
                  onLeave={scheduleClose}
                />
              </div>
            );
          })}
            </>
          ) : null}

          {marquee ? (
            <div
              data-marquee
              className="pointer-events-none absolute border border-accent bg-accent/10"
              style={{
                left: Math.min(marquee.x1, marquee.x2),
                top: Math.min(marquee.y1, marquee.y2),
                width: Math.abs(marquee.x2 - marquee.x1),
                height: Math.abs(marquee.y2 - marquee.y1),
              }}
            />
          ) : null}
        </div>

        {boundaryActive && boundary ? (
          <BoundaryPins boundary={boundary} scope={scope} onFocus={onBoundaryFocus} />
        ) : null}

        {hover ? (
          <div
            role="tooltip"
            data-node-popover
            tabIndex={0}
            aria-label={`${hover.fn.name} details`}
            className="pointer-events-auto absolute z-30 max-h-[260px] w-[324px] overflow-y-auto overscroll-contain border border-line-strong bg-panel p-2.5 shadow-2xl focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
            style={{ left: tooltip.left, top: tooltip.top }}
            onMouseEnter={cancelClose}
            onMouseLeave={scheduleClose}
            onFocus={cancelClose}
            onBlur={scheduleClose}
            onWheel={(event) => event.stopPropagation()}
            onKeyDown={(event) => {
              if (event.key === 'Escape') {
                setHover(null);
                event.stopPropagation();
              }
            }}
          >
            <div className="flex flex-wrap items-center gap-1.5">
              <span className="font-mono text-[12px] font-semibold text-ink">
                {hover.fn.name}()
              </span>
              <span className="border border-line px-1 py-0.5 font-mono text-[8.5px] uppercase tracking-[0.1em] text-faint">
                {nodeKindLabel(hover.fn)}
              </span>
              <span className="text-[10.5px] text-muted">{nodeKindText(hover.fn)}</span>
            </div>
            <div className="mt-1 break-all font-mono text-[9.5px] text-faint">{hover.fn.id}</div>
            <p className="mt-1.5 text-[11.5px] leading-4 text-muted">
              {hover.fn.description || 'No description in the manifest.'}
            </p>
            <div className="mt-2 text-[9.5px] uppercase tracking-[0.12em] text-faint">Inputs</div>
            <div className="mt-0.5 space-y-0.5">
              {(hover.fn.parameters || []).length ? (
                (hover.fn.parameters || []).map((parameter, index) => (
                  <div
                    key={parameter.inputId || `${hover.fn.id}:input:${parameter.name}:${index}`}
                    className="flex items-baseline gap-1 font-mono text-[10px] text-muted"
                  >
                    <span className="truncate text-ink">{parameter.name}</span>
                    <span className="shrink-0 text-faint">
                      {parameter.type || 'unknown'} · {parameter.inputId || 'no inputId'}
                    </span>
                  </div>
                ))
              ) : (
                <div className="font-mono text-[10px] text-faint">none</div>
              )}
            </div>
            <div className="mt-2 text-[9.5px] uppercase tracking-[0.12em] text-faint">Steps</div>
            <div className="mt-0.5 space-y-0.5">
              {(hover.fn.steps || []).length ? (
                (hover.fn.steps || []).map((step) => (
                  <div
                    key={step.id}
                    className="flex items-baseline gap-1 font-mono text-[10px] text-muted"
                  >
                    <span className="shrink-0 text-faint">{step.id}</span>
                    <span className="truncate">{step.title}</span>
                  </div>
                ))
              ) : (
                <div className="font-mono text-[10px] text-faint">none</div>
              )}
            </div>
          </div>
        ) : null}

        <div
          data-canvas-toolbar
          role="toolbar"
          aria-label="Canvas tools"
          className="absolute left-3 top-3 z-20 flex items-center gap-0.5 border border-line-strong bg-panel/95 p-0.5 shadow-lg"
        >
          {(
            [
              ['select', 'Select', 'V'],
              ['hand', 'Pan', 'H'],
            ] as const
          ).map(([value, label, key]) => (
            <button
              key={value}
              type="button"
              onClick={() => setTool(value)}
              aria-pressed={tool === value}
              title={`${label} (${key})`}
              className={`flex h-7 items-center gap-1 px-1.5 text-[10.5px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                tool === value
                  ? 'bg-accent/15 text-accent'
                  : 'text-muted hover:bg-raised hover:text-ink'
              }`}
            >
              {label}
              <kbd className="font-mono text-[9px] text-faint">[{key}]</kbd>
            </button>
          ))}
          <button
            type="button"
            onClick={fit}
            title="Fit the graph (F)"
            className="flex h-7 items-center gap-1 px-1.5 text-[10.5px] font-medium text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            Fit
            <kbd className="font-mono text-[9px] text-faint">[F]</kbd>
          </button>
        </div>

        <div
          data-zoom-controls
          className="absolute bottom-3 right-3 z-20 flex items-center gap-0.5 border border-line-strong bg-panel/95 p-0.5 shadow-lg"
        >
          <button
            type="button"
            onClick={() => zoomBy(1 / ZOOM_STEP)}
            title="Zoom out"
            aria-label="Zoom out"
            className="grid h-7 w-7 place-items-center text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            <Minus className="h-3.5 w-3.5" aria-hidden="true" />
          </button>
          <span className="w-11 text-center font-mono text-[10.5px] tabular-nums text-faint">
            {Math.round(transform.zoom * 100)}%
          </span>
          <button
            type="button"
            onClick={() => zoomBy(ZOOM_STEP)}
            title="Zoom in"
            aria-label="Zoom in"
            className="grid h-7 w-7 place-items-center text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            <Plus className="h-3.5 w-3.5" aria-hidden="true" />
          </button>
          <button
            type="button"
            onClick={fit}
            title="Fit the graph"
            aria-label="Fit the graph"
            className="grid h-7 w-7 place-items-center text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            <Maximize2 className="h-3.5 w-3.5" aria-hidden="true" />
          </button>
        </div>

        {showGraph && view.nodes.length <= 1 ? (
          <p className="pointer-events-none absolute bottom-3 left-3 max-w-[420px] bg-bg/90 px-2 py-1 text-[12px] text-muted">
            {boundaryActive
              ? 'This boundary contains one function; pins show its cross-boundary callers and callees.'
              : direction === 'forward'
                ? 'No resolved downstream calls in this scan. Double-click this leaf to open its Story.'
                : 'No resolved callers in this scan.'}
          </p>
        ) : null}
      </div>
    </div>
  );
}
