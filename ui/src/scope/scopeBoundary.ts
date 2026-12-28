/**
 * Five-level scope resolution for the workspace UI.
 *
 * Mirrors `fnscope_core::scope_boundary`: inside symbols stay detailed, while
 * callers/callees crossing the boundary collapse into grouped pins.
 */
import type { FnGraph, FnRecord } from '../types/index';

/** Explicit scope granularity. */
export type ScopeLevel = 'function' | 'class' | 'file' | 'module' | 'project';

/** One cross-boundary edge. */
export interface BoundaryEdgeView {
  direction: 'inbound' | 'outbound';
  fromId?: string | null;
  fromName: string;
  toId?: string | null;
  toName: string;
  file: string;
  line: number;
  externalModule: string;
}

/** One grouped pin. */
export interface BoundaryGroupView {
  module: string;
  count: number;
  edges: BoundaryEdgeView[];
}

/** Resolved boundary. */
export interface ScopeBoundaryView {
  level: ScopeLevel;
  id: string;
  name: string;
  path: string;
  functions: string[];
  internalEdges: Array<{ from: string; to: string; stepId: string }>;
  inbound: BoundaryEdgeView[];
  outbound: BoundaryEdgeView[];
  inboundGroups: BoundaryGroupView[];
  outboundGroups: BoundaryGroupView[];
}

/** One breadcrumb segment. */
export interface BoundaryCrumb {
  level: ScopeLevel;
  id: string;
  label: string;
}

/** Resolves a module boundary from a file path (crate/package or folder). */
export function moduleOfFile(filePath: string): string {
  const parts = filePath.replace(/\\/g, '/').split('/').filter(Boolean);
  if (!parts.length) return '';
  if ((parts[0] === 'crates' || parts[0] === 'apps') && parts.length > 1) {
    return `${parts[0]}/${parts[1]}`;
  }
  return parts[0];
}

/** Canonicalizes a bare module token to its full path prefix. */
function canonicalModule(files: string[], target: string): string {
  if (target.includes('/')) return target.replace(/\/$/, '');
  const needle = `/${target}/`.toLowerCase();
  for (const file of files) {
    const normalized = file.replace(/\\/g, '/');
    const index = normalized.toLowerCase().indexOf(needle);
    if (index >= 0) return normalized.slice(0, index + needle.length - 1);
    if (normalized.toLowerCase().startsWith(`${target.toLowerCase()}/`)) return target;
  }
  return files.length ? moduleOfFile(files[0]) : target;
}

/** Resolves one boundary by level and target (name, id or path). */
export function resolveScopeBoundary(
  graph: FnGraph,
  level: ScopeLevel,
  target: string
): ScopeBoundaryView {
  const needle = target.trim().replace(/\\/g, '/');
  const lowered = needle.toLowerCase();
  let inside: FnRecord[] = [];
  let id = 'project';
  let name = 'Project';
  let path = '';
  if (level === 'project') {
    inside = graph.functions;
  } else if (level === 'function') {
    const fn = graph.functions.find(
      (candidate) =>
        candidate.id.toLowerCase() === lowered || candidate.name.toLowerCase() === lowered
    );
    if (!fn) throw new Error(`no function matches "${target}"`);
    inside = [fn];
    id = fn.id;
    name = fn.name;
    path = fn.filePath;
  } else if (level === 'class') {
    inside = graph.functions.filter(
      (candidate) => candidate.className?.toLowerCase() === lowered
    );
    if (!inside.length) {
      inside = graph.functions.filter((candidate) =>
        (candidate.className ?? '').toLowerCase().includes(lowered)
      );
    }
    if (!inside.length) throw new Error(`no class matches "${target}"`);
    const className = inside[0].className ?? needle;
    id = className;
    name = className;
    path = inside[0].filePath;
  } else if (level === 'file') {
    inside = graph.functions.filter(
      (candidate) =>
        candidate.filePath.toLowerCase() === lowered ||
        candidate.filePath.toLowerCase().endsWith(`/${lowered}`)
    );
    if (!inside.length) throw new Error(`no file matches "${target}"`);
    id = inside[0].filePath;
    name = inside[0].filePath.split('/').pop() ?? inside[0].filePath;
    path = inside[0].filePath;
  } else {
    const module = needle.replace(/^\.\//, '').replace(/\/$/, '');
    const moduleLower = module.toLowerCase();
    inside = graph.functions.filter((candidate) => {
      const file = candidate.filePath.toLowerCase();
      const candidateModule = (candidate.module ?? '').toLowerCase();
      return (
        file.startsWith(`${moduleLower}/`) ||
        file.includes(`/${moduleLower}/`) ||
        candidateModule.startsWith(moduleLower) ||
        candidateModule === moduleLower ||
        candidateModule.includes(`/${moduleLower}`)
      );
    });
    if (!inside.length) throw new Error(`no module matches "${target}"`);
    const canonical = canonicalModule(
      inside.map((candidate) => candidate.filePath),
      module
    );
    id = canonical;
    name = canonical.split('/').pop() ?? canonical;
    path = canonical;
  }
  const ids = new Set(inside.map((fn) => fn.id));
  const byId = new Map(graph.functions.map((fn) => [fn.id, fn]));
  const internalEdges: Array<{ from: string; to: string; stepId: string }> = [];
  const outbound: BoundaryEdgeView[] = [];
  for (const fn of inside) {
    for (const step of fn.steps ?? []) {
      const calleeId = step.callsFnId;
      if (!calleeId) continue;
      if (ids.has(calleeId)) {
        internalEdges.push({ from: fn.id, to: calleeId, stepId: step.id });
      } else {
        const callee = byId.get(calleeId);
        outbound.push({
          direction: 'outbound',
          fromId: fn.id,
          fromName: fn.name,
          toId: calleeId,
          toName: callee?.name ?? calleeId,
          file: callee?.filePath ?? '',
          line: callee?.line ?? 0,
          externalModule: callee?.module ?? 'external',
        });
      }
    }
  }
  const inbound: BoundaryEdgeView[] = [];
  for (const fn of inside) {
    for (const caller of fn.calledBy ?? []) {
      if (caller.fnId && ids.has(caller.fnId)) continue;
      const record = caller.fnId ? byId.get(caller.fnId) : undefined;
      const [file, line] = splitCallSite(caller.callSite);
      inbound.push({
        direction: 'inbound',
        fromId: caller.fnId,
        fromName: caller.name,
        toId: fn.id,
        toName: fn.name,
        file: record?.filePath ?? file,
        line: record?.line ?? line,
        externalModule: record?.module ?? caller.module,
      });
    }
  }
  dedup(inbound);
  dedup(outbound);
  return {
    level,
    id,
    name,
    path,
    functions: [...ids],
    internalEdges,
    inbound,
    outbound,
    inboundGroups: group(inbound),
    outboundGroups: group(outbound),
  };
}

function splitCallSite(callSite: string): [string, number] {
  const index = callSite.lastIndexOf(':');
  if (index < 0) return [callSite, 0];
  return [callSite.slice(0, index), Number(callSite.slice(index + 1)) || 0];
}

function dedup(edges: BoundaryEdgeView[]): void {
  edges.sort(
    (left, right) =>
      left.externalModule.localeCompare(right.externalModule) ||
      left.file.localeCompare(right.file) ||
      left.line - right.line ||
      left.fromName.localeCompare(right.fromName) ||
      left.toName.localeCompare(right.toName)
  );
  for (let index = edges.length - 1; index > 0; index -= 1) {
    const current = edges[index];
    const previous = edges[index - 1];
    if (
      current.externalModule === previous.externalModule &&
      current.file === previous.file &&
      current.line === previous.line &&
      current.fromName === previous.fromName &&
      current.toName === previous.toName
    ) {
      edges.splice(index, 1);
    }
  }
}

function group(edges: BoundaryEdgeView[]): BoundaryGroupView[] {
  const groups = new Map<string, BoundaryEdgeView[]>();
  for (const edge of edges) {
    const list = groups.get(edge.externalModule) ?? [];
    list.push(edge);
    groups.set(edge.externalModule, list);
  }
  return [...groups.entries()].map(([module, list]) => ({
    module,
    count: list.length,
    edges: list,
  }));
}

/** Builds the clickable hierarchy trail for the top bar. */
export function boundaryTrail(boundary: ScopeBoundaryView): BoundaryCrumb[] {
  const trail: BoundaryCrumb[] = [{ level: 'project', id: 'project', label: 'Project' }];
  if (boundary.level === 'project') return trail;
  if (boundary.level === 'module') {
    trail.push({
      level: 'module',
      id: boundary.id,
      label: boundary.path || boundary.name,
    });
    return trail;
  }
  if (boundary.level === 'file' || boundary.level === 'function' || boundary.level === 'class') {
    const module = moduleOfFile(boundary.path);
    if (module)
      trail.push({
        level: 'module',
        id: module,
        label: module.includes('/') ? module : (module.split('/').pop() ?? module),
      });
    if (boundary.level === 'file') {
      trail.push({ level: 'file', id: boundary.id, label: boundary.name });
      return trail;
    }
    if (boundary.path) {
      trail.push({
        level: 'file',
        id: boundary.path,
        label: boundary.path.split('/').pop() ?? boundary.path,
      });
    }
    if (boundary.level === 'class') {
      trail.push({ level: 'class', id: boundary.id, label: boundary.name });
    } else {
      trail.push({ level: 'function', id: boundary.id, label: boundary.name });
    }
  }
  return trail;
}

/** One step outward: function/class -> file -> module -> project. */
export function zoomOutBoundary(
  graph: FnGraph,
  boundary: ScopeBoundaryView
): ScopeBoundaryView {
  if (boundary.level === 'project') return boundary;
  if (boundary.level === 'function' || boundary.level === 'class') {
    return resolveScopeBoundary(graph, 'file', boundary.path);
  }
  if (boundary.level === 'file') {
    return resolveScopeBoundary(graph, 'module', moduleOfFile(boundary.path));
  }
  return resolveScopeBoundary(graph, 'project', '');
}

/** One step inward: project -> module -> file -> first function. */
export function zoomInBoundary(
  graph: FnGraph,
  boundary: ScopeBoundaryView,
  preferredFnId?: string | null
): ScopeBoundaryView {
  const preferred = preferredFnId
    ? graph.functions.find((fn) => fn.id === preferredFnId)
    : undefined;
  const inside = (fn: FnRecord | undefined) =>
    Boolean(fn && boundary.functions.includes(fn.id));
  if (boundary.level === 'function' || boundary.level === 'project') {
    if (boundary.level === 'function') return boundary;
    const anchor = preferred ?? graph.functions[0];
    const module = anchor ? moduleOfFile(anchor.filePath) : '';
    return module ? resolveScopeBoundary(graph, 'module', module) : boundary;
  }
  if (boundary.level === 'module') {
    const anchor = inside(preferred)
      ? preferred
      : graph.functions.find((fn) => boundary.functions.includes(fn.id));
    return anchor ? resolveScopeBoundary(graph, 'file', anchor.filePath) : boundary;
  }
  const anchor = inside(preferred)
    ? preferred
    : graph.functions.find((fn) => boundary.functions.includes(fn.id));
  return anchor ? resolveScopeBoundary(graph, 'function', anchor.id) : boundary;
}
