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
  visibleBlockIds: string[];
}

/** Serialized shape sent on every operator turn. */
export interface ActiveContextHeader {
  activeScope: string | null;
  activeView: ViewId;
  selected: SelectedBlock | null;
  openDrawer: OpenDrawer | null;
  visibleBlockIds: string[];
}

/** At most this many canvas ids; keeps a turn small on a large project. */
export const MAX_VISIBLE_BLOCK_IDS = 24;
/** Serialized header ceiling, measured in characters. */
export const MAX_HEADER_CHARS = 900;

function clip(value: string, limit: number): string {
  return value.length > limit ? value.slice(0, limit) : value;
}

/**
 * Builds the compact header. Duplicate and empty ids are dropped so the model
 * cannot infer a block count from repeated state.
 */
export function buildContextHeader(input: ActiveContextInput): ActiveContextHeader {
  const seen = new Set<string>();
  const visibleBlockIds: string[] = [];
  for (const raw of input.visibleBlockIds) {
    const id = raw.trim();
    if (!id || seen.has(id)) continue;
    seen.add(id);
    visibleBlockIds.push(clip(id, 120));
    if (visibleBlockIds.length >= MAX_VISIBLE_BLOCK_IDS) break;
  }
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
    visibleBlockIds,
  };
}

/**
 * One-line JSON. If the header is still too long, ids are dropped from the
 * tail until it fits; the shape stays valid and the remaining ids stay true.
 */
export function serializeContextHeader(header: ActiveContextHeader): string {
  let ids = header.visibleBlockIds;
  let serialized = JSON.stringify({ ...header, visibleBlockIds: ids });
  while (serialized.length > MAX_HEADER_CHARS && ids.length > 0) {
    ids = ids.slice(0, -1);
    serialized = JSON.stringify({ ...header, visibleBlockIds: ids });
  }
  return serialized;
}
