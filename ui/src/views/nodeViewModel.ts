import type { FnGraph, FnRecord } from '../types/index';
import type { ScopeBoundaryView } from '../scope/scopeBoundary';

/** Which way the node canvas walks from the selected function. */
export type NodeDirection = 'forward' | 'backward';

/** One resolved call edge, carrying the step that made the call. */
export interface NodeEdge {
  from: string;
  to: string;
  /** Per-function step id that owns the call. */
  stepId: string;
  /** Function that owns the step. */
  fnId: string;
}

/** One reachable node plus its BFS distance from the anchor. */
export interface NodeLayer {
  depth: number;
  nodes: FnRecord[];
}

/** Bounded reachability result rendered by the Node view. */
export interface NodeGraphView {
  rootId: string;
  direction: NodeDirection;
  nodes: FnRecord[];
  edges: NodeEdge[];
  layers: NodeLayer[];
  truncated: boolean;
}

/** Hard caps keep the canvas from turning into a whole-project dump. */
export const NODE_LIMIT = 30;
/** How many call hops the default view follows before it stops. */
export const NODE_DEPTH = 4;

/** Zoom bounds for the canvas controls and wheel. */
export const MIN_ZOOM = 0.35;
/** Upper zoom bound; blocks stay legible without turning into giant cards. */
export const MAX_ZOOM = 2.5;
/** Fit may magnify a tiny graph so one or two cards are not lost in the viewport. */
export const FIT_MAX_ZOOM = 1.6;
/** Fit may shrink below the manual floor so a large graph is fully visible. */
export const FIT_MIN_ZOOM = 0.1;

/** A pan/zoom transform in viewport pixels. */
export interface CanvasTransform {
  zoom: number;
  x: number;
  y: number;
}

/** Keep a zoom factor inside the supported range. */
export function clampZoom(value: number): number {
  return Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, value));
}

/**
 * Zoom around one viewport point. The world point under the cursor stays put,
 * which is what makes wheel/pinch zoom feel anchored instead of jumping.
 */
export function zoomAtPoint(
  current: CanvasTransform,
  nextZoom: number,
  pointX: number,
  pointY: number
): CanvasTransform {
  const zoom = clampZoom(nextZoom);
  return {
    zoom,
    x: pointX - ((pointX - current.x) / current.zoom) * zoom,
    y: pointY - ((pointY - current.y) / current.zoom) * zoom,
  };
}

/**
 * Fit the visible world into a viewport with padding.
 *
 * A small graph is magnified up to 160% so one or two cards stay readable;
 * a large graph shrinks to a 10% floor so the whole bounded reachability view
 * fits. Manual zoom keeps its own 35–250% range in `clampZoom`.
 */
export function fitCanvas(
  viewportWidth: number,
  viewportHeight: number,
  worldWidth: number,
  worldHeight: number,
  padding = 32,
  maxZoom = FIT_MAX_ZOOM,
  minZoom = FIT_MIN_ZOOM
): CanvasTransform {
  if (viewportWidth <= 0 || viewportHeight <= 0 || worldWidth <= 0 || worldHeight <= 0) {
    return { zoom: 1, x: 0, y: 0 };
  }
  const availableWidth = Math.max(1, viewportWidth - padding * 2);
  const availableHeight = Math.max(1, viewportHeight - padding * 2);
  const fitted = Math.min(availableWidth / worldWidth, availableHeight / worldHeight);
  const zoom = Math.min(maxZoom, Math.max(minZoom, fitted));
  return {
    zoom,
    x: (viewportWidth - worldWidth * zoom) / 2,
    y: (viewportHeight - worldHeight * zoom) / 2,
  };
}

/** A function is a downstream leaf when no resolved step calls another function. */
export function isLeafFunction(fn: FnRecord): boolean {
  return !(fn.steps || []).some((step) => Boolean(step.callsFnId));
}

/** A screen-space rectangle used for popover collision checks. */
export interface Rect {
  left: number;
  top: number;
  width: number;
  height: number;
}

/**
 * Choose a popover slot close to the anchor that covers no card when one exists.
 *
 * Candidates are a small ring of positions around the hovered card. A zero-card-
 * overlap slot wins; among those, the smallest gap to the anchor wins. Only when
 * every near slot overlaps does it choose the least-overlapping near slot, so
 * the panel never jumps to a distant viewport corner.
 */
export function placePopover(
  anchor: Rect,
  obstacles: Rect[],
  viewportWidth: number,
  viewportHeight: number,
  width = 324,
  height = 260,
  gap = 10
): { left: number; top: number } {
  const maxLeft = Math.max(8, viewportWidth - width - 8);
  const maxTop = Math.max(8, viewportHeight - height - 8);
  const clampX = (value: number) => Math.max(8, Math.min(value, maxLeft));
  const clampY = (value: number) => Math.max(8, Math.min(value, maxTop));
  // The hovered card is always an obstacle, even when the caller omits it.
  const blockers = [anchor, ...obstacles];

  const xCandidates = [
    anchor.left + anchor.width + gap,
    anchor.left,
    anchor.left - width - gap,
    anchor.left + anchor.width - width,
    anchor.left + (anchor.width - width) / 2,
    anchor.left + anchor.width + gap * 2,
    anchor.left - width - gap * 2,
  ];
  const yCandidates = [
    anchor.top,
    anchor.top + anchor.height + gap,
    anchor.top - height - gap,
    anchor.top + anchor.height - height,
    anchor.top + (anchor.height - height) / 2,
    anchor.top + anchor.height + gap * 2,
    anchor.top - height - gap * 2,
  ];

  const gapToAnchor = (left: number, top: number) => {
    const horizontal = Math.max(
      0,
      Math.max(anchor.left - (left + width), left - (anchor.left + anchor.width))
    );
    const vertical = Math.max(
      0,
      Math.max(anchor.top - (top + height), top - (anchor.top + anchor.height))
    );
    return horizontal + vertical;
  };

  let bestFree: { left: number; top: number; distance: number; order: number } | null = null;
  let bestOverlap:
    | { left: number; top: number; overlap: number; distance: number; order: number }
    | null = null;

  for (let xIndex = 0; xIndex < xCandidates.length; xIndex += 1) {
    for (let yIndex = 0; yIndex < yCandidates.length; yIndex += 1) {
      const left = clampX(xCandidates[xIndex]);
      const top = clampY(yCandidates[yIndex]);
      let overlap = 0;
      for (const obstacle of blockers) {
        const overlapWidth = Math.max(
          0,
          Math.min(left + width, obstacle.left + obstacle.width) - Math.max(left, obstacle.left)
        );
        const overlapHeight = Math.max(
          0,
          Math.min(top + height, obstacle.top + obstacle.height) - Math.max(top, obstacle.top)
        );
        overlap += overlapWidth * overlapHeight;
      }
      const distance = gapToAnchor(left, top);
      const order = xIndex * 10 + yIndex;
      if (overlap === 0) {
        if (
          !bestFree ||
          distance < bestFree.distance ||
          (distance === bestFree.distance && order < bestFree.order)
        ) {
          bestFree = { left, top, distance, order };
        }
      }
      if (
        !bestOverlap ||
        overlap < bestOverlap.overlap ||
        (overlap === bestOverlap.overlap &&
          (distance < bestOverlap.distance ||
            (distance === bestOverlap.distance && order < bestOverlap.order)))
      ) {
        bestOverlap = { left, top, overlap, distance, order };
      }
    }
  }

  if (bestFree) return { left: bestFree.left, top: bestFree.top };
  return bestOverlap
    ? { left: bestOverlap.left, top: bestOverlap.top }
    : { left: clampX(anchor.left + anchor.width + gap), top: clampY(anchor.top) };
}

/** Compact badge text: constructor, class method, or free function. */
export function nodeKindLabel(fn: FnRecord): 'CTOR' | 'CLASS' | 'FN' {
  if (fn.name === 'constructor') return 'CTOR';
  if (fn.className) return 'CLASS';
  return 'FN';
}

/** Human-readable kind used by the hover preview. */
export function nodeKindText(fn: FnRecord): string {
  if (fn.name === 'constructor') return 'Constructor';
  if (fn.className) return `Class method${fn.className ? ` · ${fn.className}` : ''}`;
  return 'Function';
}

/**
 * Build a bounded, anchored reachability graph. Forward walks resolved
 * `callsFnId` edges; backward reverses the same edges, so both directions show
 * the real call flow and carry the step that made it.
 */
export function buildNodeView(
  graph: FnGraph,
  rootId: string,
  direction: NodeDirection,
  limit = NODE_LIMIT,
  depthLimit = NODE_DEPTH
): NodeGraphView {
  const index = new Map((graph.functions || []).map((fn) => [fn.id, fn]));
  const forward = new Map<string, NodeEdge[]>();
  const backward = new Map<string, NodeEdge[]>();
  const allEdges: NodeEdge[] = [];
  const seenEdges = new Set<string>();

  for (const fn of graph.functions || []) {
    for (const step of fn.steps || []) {
      if (!step.callsFnId || !index.has(step.callsFnId)) continue;
      const edge: NodeEdge = {
        from: fn.id,
        to: step.callsFnId,
        stepId: step.id,
        fnId: fn.id,
      };
      const key = `${edge.from}\u0000${edge.to}\u0000${edge.stepId}`;
      if (seenEdges.has(key)) continue;
      seenEdges.add(key);
      allEdges.push(edge);
      const out = forward.get(edge.from) ?? [];
      out.push(edge);
      forward.set(edge.from, out);
      const incoming = backward.get(edge.to) ?? [];
      incoming.push(edge);
      backward.set(edge.to, incoming);
    }
  }

  const adjacency = direction === 'forward' ? forward : backward;
  const depthOf = new Map<string, number>([[rootId, 0]]);
  const order: string[] = [];
  const queue: string[] = [rootId];
  let truncated = false;

  while (queue.length) {
    if (order.length >= limit) {
      truncated = true;
      break;
    }
    const id = queue.shift() as string;
    order.push(id);
    const depth = depthOf.get(id) ?? 0;
    const nextEdges = adjacency.get(id) ?? [];
    if (depth >= depthLimit) {
      if (
        nextEdges.some((edge) => {
          const next = direction === 'forward' ? edge.to : edge.from;
          return !depthOf.has(next);
        })
      ) {
        truncated = true;
      }
      continue;
    }
    for (const edge of nextEdges) {
      const next = direction === 'forward' ? edge.to : edge.from;
      if (!index.has(next) || depthOf.has(next)) continue;
      depthOf.set(next, depth + 1);
      queue.push(next);
    }
  }

  const layersById = new Map<number, FnRecord[]>();
  for (const id of order) {
    const fn = index.get(id);
    if (!fn) continue;
    const depth = depthOf.get(id) ?? 0;
    const layer = layersById.get(depth) ?? [];
    layer.push(fn);
    layersById.set(depth, layer);
  }

  const nodes = order.map((id) => index.get(id)).filter((fn): fn is FnRecord => Boolean(fn));
  const selected = new Set(nodes.map((fn) => fn.id));
  const edges = allEdges.filter((edge) => selected.has(edge.from) && selected.has(edge.to));
  const layers = [...layersById.entries()]
    .sort(([left], [right]) => left - right)
    .map(([depth, layerNodes]) => ({ depth, nodes: layerNodes }));

  return {
    rootId,
    direction,
    nodes,
    edges,
    layers,
    truncated,
  };
}

/**
 * Builds the boundary canvas: every internal function and internal edge, with
 * callers/callees across the boundary left to the pin overlay.
 */
export function buildBoundaryView(
  graph: FnGraph,
  boundary: ScopeBoundaryView,
  limit = NODE_LIMIT
): NodeGraphView {
  const index = new Map((graph.functions || []).map((fn) => [fn.id, fn]));
  const nodes = boundary.functions
    .map((id) => index.get(id))
    .filter((fn): fn is FnRecord => Boolean(fn))
    .slice(0, limit);
  const selected = new Set(nodes.map((fn) => fn.id));
  const edges: NodeEdge[] = boundary.internalEdges
    .filter((edge) => selected.has(edge.from) && selected.has(edge.to))
    .map((edge) => ({
      from: edge.from,
      to: edge.to,
      stepId: edge.stepId,
      fnId: edge.from,
    }));
  const incoming = new Set(edges.map((edge) => edge.to));
  let roots = nodes.filter((fn) => !incoming.has(fn.id)).map((fn) => fn.id);
  if (!roots.length && nodes.length) roots = [nodes[0].id];
  const forward = new Map<string, string[]>();
  for (const edge of edges) {
    const next = forward.get(edge.from) ?? [];
    next.push(edge.to);
    forward.set(edge.from, next);
  }
  const depthOf = new Map<string, number>();
  const queue = roots.map((id) => ({ id, depth: 0 }));
  for (const root of queue) depthOf.set(root.id, 0);
  while (queue.length) {
    const current = queue.shift() as { id: string; depth: number };
    for (const next of forward.get(current.id) ?? []) {
      if (depthOf.has(next)) continue;
      depthOf.set(next, current.depth + 1);
      queue.push({ id: next, depth: current.depth + 1 });
    }
  }
  for (const fn of nodes) {
    if (!depthOf.has(fn.id)) depthOf.set(fn.id, 0);
  }
  const layersById = new Map<number, FnRecord[]>();
  for (const fn of nodes) {
    const depth = depthOf.get(fn.id) ?? 0;
    const layer = layersById.get(depth) ?? [];
    layer.push(fn);
    layersById.set(depth, layer);
  }
  return {
    rootId: boundary.id,
    direction: 'forward',
    nodes,
    edges,
    layers: [...layersById.entries()]
      .sort(([left], [right]) => left - right)
      .map(([depth, layerNodes]) => ({ depth, nodes: layerNodes })),
    truncated: boundary.functions.length > limit,
  };
}

/** Every input id a function exposes; empty ids are skipped for old manifests. */
export function inputIdsFor(fn: FnRecord): string[] {
  return (fn.parameters || [])
    .map((parameter) => parameter.inputId)
    .filter((inputId): inputId is string => Boolean(inputId));
}

/** Global step id used by traces and the node canvas. */
export function globalStepId(fnId: string, stepId: string): string {
  return `${fnId}:${stepId}`;
}

/** What a pointer-down on the canvas viewport should begin. */
export type CanvasGesture = 'pan' | 'marquee' | 'none';

/** Active canvas tool; Space is a temporary hand on top of either. */
export type CanvasTool = 'select' | 'hand';

/** The pointer-down decision for the Node canvas, kept pure for regression tests. */
export function canvasGestureFor(options: {
  /** The native DOM target is a descendant of the viewport, not a portal. */
  insideCanvas: boolean;
  /** The target is a card or other interactive canvas child. */
  interactive: boolean;
  /** The target is a control (popover, toolbar, zoom) that owns its click. */
  controls?: boolean;
  button: number;
  /** Space is held, which turns a left drag into a pan. */
  space: boolean;
  /** Persistent hand tool: a left drag pans even over cards. */
  tool?: CanvasTool;
}): CanvasGesture {
  // React portals keep the React tree for bubbling, so a dialog appended to
  // document.body still reaches this handler. Its native target is outside the
  // viewport; capturing the pointer here would swallow the dialog's click.
  if (!options.insideCanvas || options.controls) return 'none';
  // The hand tool and Space pan anywhere on the canvas, cards included; a
  // middle-click drag pans regardless of the tool.
  const hand = options.tool === 'hand' || options.space;
  if (options.button === 1 || (options.button === 0 && hand)) return 'pan';
  if (options.interactive) return 'none';
  if (options.button === 0) return 'marquee';
  return 'none';
}
