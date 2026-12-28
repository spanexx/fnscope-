/**
 * Pure builder for the compact `ScreenSnapshot` attached to every ask.
 * The agent sees exactly what the user sees: view, focus, selection, panels,
 * invoke mode and any visible error banner.
 */
import type { ScreenSnapshot, ScreenSnapshotPanel, ThemeName, ViewId } from '../types/index';
import type { ScopeBoundaryView } from '../scope/scopeBoundary';

/** What the workspace currently has open; raw state, not React nodes. */
export interface ScreenSnapshotInput {
  view: ViewId;
  theme?: ThemeName;
  terminalOpen: boolean;
  terminalTab?: 'cards' | 'pty';
  terminalSessionId?: string | null;
  fn: { id: string; name: string; filePath: string } | null;
  schemaIds: string[];
  draftIds: string[];
  edgeIds?: string[];
  assistantOpen: boolean;
  drawerOpen: boolean;
  inspectorOpen: boolean;
  /** True when this scope stores any schema or draft block. */
  hasBlueprint: boolean;
  invokeMode: 'simulate' | 'live';
  panelModes?: Partial<Record<'assistant' | 'terminal' | 'inspector' | 'diff' | 'breadcrumbs', ScreenSnapshotPanel['mode']>>;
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

function unique(values: readonly string[]): string[] {
  return [...new Set(values.filter((value) => typeof value === 'string' && value.length > 0))];
}

function panel(open: boolean, mode: ScreenSnapshotPanel['mode'] = 'docked'): ScreenSnapshotPanel {
  return { open, mode };
}

/** Builds one compact snapshot; arrays are de-duplicated and stable. */
export function buildScreenSnapshot(input: ScreenSnapshotInput): ScreenSnapshot {
  const schemaSelectedIds = unique(input.schemaIds);
  const draftSelectedIds = unique(input.draftIds);
  const nodeIds = unique([
    ...(input.fn ? [input.fn.id] : []),
    ...schemaSelectedIds,
    ...draftSelectedIds,
  ]);
  const edgeIds = unique(input.edgeIds ?? []);
  const view = input.view;
  const modes = input.panelModes ?? {};
  const terminalSessionId =
    typeof input.terminalSessionId === 'string' && input.terminalSessionId.trim()
      ? input.terminalSessionId.trim()
      : null;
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
    // Blueprint is an inspector state, not a canvas view; the canonical ViewId
    // keeps `view` directly comparable with app.navigate/ui.switchView.
    view,
    theme: input.theme ?? 'paper',
    inspectorOpen: input.inspectorOpen,
    hasBlueprint: input.hasBlueprint,
    scope: focus,
    selection: { nodeIds, edgeIds, draftSelectedIds, schemaSelectedIds },
    draftSelectedIds,
    schemaSelectedIds,
    panels: {
      assistant: panel(input.assistantOpen, modes.assistant),
      terminal: panel(input.terminalOpen, modes.terminal),
      inspector: panel(input.inspectorOpen, modes.inspector),
      diff: panel(input.view === 'split', modes.diff),
      breadcrumbs: panel(Boolean(input.boundary), modes.breadcrumbs),
    },
    terminal: {
      open: input.terminalOpen,
      tab: input.terminalTab ?? 'pty',
      sessionId: terminalSessionId,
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
    .filter(([, entry]) => entry.open)
    .map(([name, entry]) => `${name}:${entry.mode}`)
    .join(', ');
  const boundary =
    snapshot.scope.level === 'project'
      ? ''
      : `; scope=${snapshot.scope.level}:${snapshot.scope.id ?? snapshot.scope.name}; internal=${
          snapshot.scope.internalNodes ?? 0
        }; inbound=${snapshot.scope.inboundPins ?? 0}; outbound=${
          snapshot.scope.outboundPins ?? 0
        }`;
  return `view=${snapshot.view}; theme=${snapshot.theme}; inspector=${snapshot.inspectorOpen ? 'open' : 'closed'}; blueprint=${snapshot.hasBlueprint ? 'yes' : 'no'}; focus=${focus}; selected=${snapshot.selection.nodeIds.join(',') || 'none'}; edges=${snapshot.selection.edgeIds.join(',') || 'none'}; drafts=${snapshot.selection.draftSelectedIds.join(',') || 'none'}; schemas=${snapshot.selection.schemaSelectedIds.join(',') || 'none'}; panels=${panels || 'none'}; terminal=${snapshot.terminal.open ? snapshot.terminal.tab : 'closed'}${snapshot.terminal.sessionId ? `:${snapshot.terminal.sessionId}` : ''}; invoke=${snapshot.invokeMode}${boundary}${snapshot.error ? `; error=${snapshot.error}` : ''}`;
}
