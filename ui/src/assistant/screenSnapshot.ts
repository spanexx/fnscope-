/**
 * Pure builder for the compact `ScreenSnapshot` attached to every ask.
 * The agent sees exactly what the user sees: view, focus, selection, panels,
 * invoke mode and any visible error banner.
 */
import type { ScreenSnapshot, ScreenView, ViewId } from '../lib/types';
import type { ScopeBoundaryView } from '../lib/scopeBoundary';

/** What the workspace currently has open; raw state, not React nodes. */
export interface ScreenSnapshotInput {
  view: ViewId;
  terminalOpen: boolean;
  fn: { id: string; name: string; filePath: string } | null;
  schemaIds: string[];
  draftIds: string[];
  assistantOpen: boolean;
  drawerOpen: boolean;
  inspectorOpen: boolean;
  invokeMode: 'simulate' | 'live';
  boundary?: ScopeBoundaryView | null;
  highlight?: {
    nodeIds: string[];
    edgeIds: string[];
    file?: string;
    line?: number;
    reason?: string;
  } | null;
  error?: string | null;
}

/** Maps the canvas view plus terminal state to the coarse agent view. */
export function screenViewFor(view: ViewId, terminalOpen: boolean): ScreenView {
  if (terminalOpen) return 'terminal';
  if (view === 'story') return 'code';
  if (view === 'split') return 'diff';
  return 'graph';
}

/** Builds one compact snapshot; arrays are de-duplicated and stable. */
export function buildScreenSnapshot(input: ScreenSnapshotInput): ScreenSnapshot {
  const nodeIds = [
    ...new Set([
      ...(input.fn ? [input.fn.id] : []),
      ...input.schemaIds,
      ...input.draftIds,
    ]),
  ];
  const view = screenViewFor(input.view, input.terminalOpen);
  const focus = input.boundary
    ? {
        level: input.boundary.level,
        kind: input.boundary.level,
        id: input.boundary.id,
        name: input.boundary.name,
        ...(input.boundary.path ? { file: input.boundary.path, path: input.boundary.path } : {}),
        internalNodes: input.boundary.functions.length,
        inboundPins: input.boundary.inbound.length,
        outboundPins: input.boundary.outbound.length,
      }
    : input.fn
      ? {
          level: 'function' as const,
          kind: 'function',
          id: input.fn.id,
          name: input.fn.name,
          file: input.fn.filePath,
        }
      : { level: 'project' as const };
  return {
    // An open inspector is the blueprint canvas even when the underlying view
    // was the map; the user is looking at the data model editor.
    view: input.inspectorOpen && view !== 'terminal' ? 'blueprint' : view,
    scope: focus,
    selection: { nodeIds, edgeIds: [] },
    panels: {
      assistant: input.assistantOpen,
      terminal: input.terminalOpen,
      inspector: input.inspectorOpen,
      diff: input.view === 'split',
      breadcrumbs: Boolean(input.boundary),
    },
    invokeMode: input.invokeMode,
    ...(input.highlight &&
    (input.highlight.nodeIds.length ||
      input.highlight.edgeIds.length ||
      input.highlight.file)
      ? {
          highlight: {
            nodeIds: input.highlight.nodeIds,
            edgeIds: input.highlight.edgeIds,
            ...(input.highlight.file ? { file: input.highlight.file } : {}),
            ...(input.highlight.line !== undefined ? { line: input.highlight.line } : {}),
            ...(input.highlight.reason ? { reason: input.highlight.reason } : {}),
          },
        }
      : {}),
    ...(input.error?.trim() ? { error: input.error.trim() } : {}),
  };
}

/** Compact one-line description for the prompt tail. */
export function screenSnapshotLine(snapshot: ScreenSnapshot): string {
  const focus =
    snapshot.scope.level === 'function'
      ? `${snapshot.scope.name} (${snapshot.scope.file})`
      : [snapshot.scope.level, snapshot.scope.name].filter(Boolean).join(':');
  const panels = Object.entries(snapshot.panels)
    .filter(([, open]) => open)
    .map(([name]) => name)
    .join(', ');
  const boundary =
    snapshot.scope.level === 'project'
      ? ''
      : `; scope=${snapshot.scope.level}:${snapshot.scope.id ?? snapshot.scope.name}; internal=${
          snapshot.scope.internalNodes ?? 0
        }; inbound=${snapshot.scope.inboundPins ?? 0}; outbound=${
          snapshot.scope.outboundPins ?? 0
        }`;
  return `view=${snapshot.view}; focus=${focus}; selected=${snapshot.selection.nodeIds.join(',') || 'none'}; panels=${panels || 'none'}; invoke=${snapshot.invokeMode}${boundary}${snapshot.error ? `; error=${snapshot.error}` : ''}`;
}
