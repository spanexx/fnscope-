import type { FnGraph, FnRecord } from './types';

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

/** Fit a world into a viewport with padding, never zooming past 100%. */
export function fitCanvas(
  viewportWidth: number,
  viewportHeight: number,
  worldWidth: number,
  worldHeight: number,
  padding = 24
): CanvasTransform {
  if (viewportWidth <= 0 || viewportHeight <= 0 || worldWidth <= 0 || worldHeight <= 0) {
    return { zoom: 1, x: 0, y: 0 };
  }
  const zoom = clampZoom(
    Math.min(1, (viewportWidth - padding * 2) / worldWidth, (viewportHeight - padding * 2) / worldHeight)
  );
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

/** Clamp a hover popover inside the visible canvas. */
export function popoverPosition(
  anchorX: number,
  anchorY: number,
  viewportWidth: number,
  viewportHeight: number,
  width = 324,
  height = 260
): { left: number; top: number } {
  return {
    left: Math.max(8, Math.min(anchorX, viewportWidth - width - 8)),
    top: Math.max(8, Math.min(anchorY, viewportHeight - height - 8)),
  };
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
