import type { DraftFnRecord, FnRecord, SchemaRecord } from '../types/index';
import { edgeTargetId, edgeTargetKind } from '../drafts/index';

/**
 * One primary inspection target shared by every canvas view. A function, a
 * Schema Block and a draft block are mutually exclusive at the top level; the
 * Node canvas keeps its own multi-select for schemas and drafts.
 */
export type CanvasSelection = { kind: 'fn' | 'schema' | 'draft'; id: string } | null;

/** Stable option value for the inline switcher; empty means scope mode. */
export function selectionKey(selection: CanvasSelection): string {
  if (!selection || !selection.id) return '';
  return `${selection.kind}:${selection.id}`;
}

/** Parse a switcher value back into a selection; anything unrecognised is scope mode. */
export function parseSelectionKey(key: string): CanvasSelection {
  const raw = String(key ?? '');
  const colon = raw.indexOf(':');
  if (colon <= 0) return null;
  const kind = raw.slice(0, colon);
  const id = raw.slice(colon + 1);
  if (!id) return null;
  if (kind !== 'fn' && kind !== 'schema' && kind !== 'draft') return null;
  return { kind, id };
}

/** Records the label lookup may draw from; a selected record is preferred. */
export interface SelectionLabelContext {
  fn: FnRecord | null;
  schemas: SchemaRecord[];
  drafts: DraftFnRecord[];
}

/** Human label for the switcher and the view headers; never invents a name. */
export function selectionLabel(
  selection: CanvasSelection,
  context: SelectionLabelContext
): string {
  if (!selection || !selection.id) return 'Scope overview';
  if (selection.kind === 'fn') {
    const fn = context.fn && context.fn.id === selection.id ? context.fn : null;
    return fn ? `${fn.name}()` : selection.id;
  }
  if (selection.kind === 'schema') {
    const schema = context.schemas.find((entry) => entry.id === selection.id);
    return schema ? schema.name : selection.id;
  }
  const draft = context.drafts.find((entry) => entry.id === selection.id);
  return draft ? draft.name : selection.id;
}

/** What a view actually has to render after resolving ids against the real lists. */
export type ResolvedKind = 'fn' | 'schema' | 'draft' | 'scope';

export interface ResolvedSelection {
  kind: ResolvedKind;
  fn?: FnRecord;
  schema?: SchemaRecord;
  draft?: DraftFnRecord;
}

/**
 * Resolve a selection to real records. A missing record falls back to scope
 * mode so a deleted block can never strand a view on a broken target.
 */
export function resolveSelection(
  context: SelectionLabelContext,
  selection: CanvasSelection
): ResolvedSelection {
  if (!selection || !selection.id) return { kind: 'scope' };
  if (selection.kind === 'fn') {
    const fn = context.fn && context.fn.id === selection.id ? context.fn : null;
    return fn ? { kind: 'fn', fn } : { kind: 'scope' };
  }
  if (selection.kind === 'schema') {
    const schema = context.schemas.find((entry) => entry.id === selection.id);
    return schema ? { kind: 'schema', schema } : { kind: 'scope' };
  }
  const draft = context.drafts.find((entry) => entry.id === selection.id);
  return draft ? { kind: 'draft', draft } : { kind: 'scope' };
}

/** One draft that touches a schema, with the verbs recorded on its edges. */
export interface DraftNeighbour {
  draft: DraftFnRecord;
  kinds: string[];
}

export interface SchemaNeighbourhood {
  inbound: SchemaRecord[];
  outbound: SchemaRecord[];
  drafts: DraftNeighbour[];
}

/** Relations are directional in the model; both sides are derived from real rows. */
export function schemaNeighbourhood(
  schema: SchemaRecord,
  schemas: SchemaRecord[],
  drafts: DraftFnRecord[]
): SchemaNeighbourhood {
  const inbound = schemas.filter((candidate) =>
    (candidate.relations || []).some((relation) => relation.targetSchemaId === schema.id)
  );
  const outboundIds = new Set(
    (schema.relations || [])
      .map((relation) => relation.targetSchemaId)
      .filter((id): id is string => Boolean(id))
  );
  const outbound = schemas.filter((candidate) => outboundIds.has(candidate.id));

  const touching: DraftNeighbour[] = [];
  for (const draft of drafts) {
    const edges = (draft.edges || []).filter(
      (edge) =>
        edgeTargetKind(edge) === 'schema' && edgeTargetId(edge) === schema.id
    );
    if (!edges.length) continue;
    const kinds: string[] = [];
    for (const edge of edges) {
      const kind = String(edge.kind ?? '').trim();
      if (kind && !kinds.includes(kind)) kinds.push(kind);
    }
    touching.push({ draft, kinds });
  }

  return { inbound, outbound, drafts: touching };
}

/** Schema targets of a draft, deduped by id and kept in edge order. */
export function draftSchemaTargets(
  draft: DraftFnRecord,
  schemas: SchemaRecord[]
): SchemaRecord[] {
  const seen = new Set<string>();
  const targets: SchemaRecord[] = [];
  for (const edge of draft.edges || []) {
    if (edgeTargetKind(edge) !== 'schema') continue;
    const id = edgeTargetId(edge);
    if (!id || seen.has(id)) continue;
    seen.add(id);
    const schema = schemas.find((candidate) => candidate.id === id);
    if (schema) targets.push(schema);
  }
  return targets;
}
