import type { ViewId } from '../types/index';

/** What the assistant needs to know about the current surface, and nothing more. */
export interface SelectedBlock {
  kind: 'function' | 'schema' | 'draft';
  id: string;
}

/** The drawer that currently owns the right rail, if any. */
export interface OpenDrawer {
  kind: 'schema' | 'draft' | 'invoke' | 'assistant';
  id?: string;
}

export interface ActiveContextInput {
  activeScope: string | null;
  activeView: ViewId;
  selected: SelectedBlock | null;
  openDrawer: OpenDrawer | null;
}

/** Serialized shape sent on every operator turn. */
export interface ActiveContextHeader {
  activeScope: string | null;
  activeView: ViewId;
  selected: SelectedBlock | null;
  openDrawer: OpenDrawer | null;
}

function clip(value: string, limit: number): string {
  return value.length > limit ? value.slice(0, limit) : value;
}

/**
 * Builds the compact header. The misleading `visibleBlockIds` list is not
 * emitted: the screen snapshot already carries selection and scope truth.
 */
export function buildContextHeader(input: ActiveContextInput): ActiveContextHeader {
  return {
    activeScope: input.activeScope ? clip(input.activeScope.trim(), 160) : null,
    activeView: input.activeView,
    selected: input.selected ? { kind: input.selected.kind, id: clip(input.selected.id, 120) } : null,
    openDrawer: input.openDrawer
      ? {
          kind: input.openDrawer.kind,
          ...(input.openDrawer.id ? { id: clip(input.openDrawer.id, 120) } : {}),
        }
      : null,
  };
}

/** One-line JSON for the hidden active-context block. */
export function serializeContextHeader(header: ActiveContextHeader): string {
  return JSON.stringify(header);
}
