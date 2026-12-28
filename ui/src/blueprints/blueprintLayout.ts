import { DRAFT_CARD_HEIGHT, DRAFT_CARD_WIDTH, edgeTargetId } from '../drafts/index';
import { SCHEMA_CARD_HEIGHT, SCHEMA_CARD_WIDTH } from '../schemas/schema';
import type { DraftFnRecord, SchemaRecord } from '../types/index';

/** Scene padding around the first and last swimlane card. */
export const SWIMLANE_PAD = 24;
/** Left edge of column N is `SWIMLANE_PAD + N * SWIMLANE_COLUMN_STEP`. */
export const SWIMLANE_COLUMN_STEP = 360;
/** Vertical gap between two cards in the same column. */
export const SWIMLANE_ROW_GAP = 36;
/** Rows align across columns, so both card kinds share the taller footprint. */
export const SWIMLANE_ROW_HEIGHT = Math.max(DRAFT_CARD_HEIGHT, SCHEMA_CARD_HEIGHT);

/** Semantic column a block belongs to: entry/validation, service, or data. */
export type BlueprintColumn = 'entry' | 'service' | 'schema';

/** Deterministic computed positions for one scope's authored blocks. */
export interface BlueprintSwimlanes {
  draftPositions: Record<string, { x: number; y: number }>;
  schemaPositions: Record<string, { x: number; y: number }>;
  columns: Record<string, BlueprintColumn>;
  entry: string[];
  service: string[];
  schema: string[];
  width: number;
  height: number;
}

/** Naming that marks an entry/validation block even when something calls it. */
const ENTRY_NAME = /^(validate|handler|handle|controller|resolve|receive|accept|authorize)/i;
/** Naming that marks orchestration work, so a root service is not mistaken for entry. */
const SERVICE_NAME =
  /^(create|update|delete|transition|calculate|cancel|process|submit|publish|notify|schedule|apply|execute|run|build|generate)/i;

function edgeTarget(edge: { targetId?: string; targetSchemaId?: string; targetDraftId?: string }): string {
  return edgeTargetId(edge as Parameters<typeof edgeTargetId>[0]);
}

function draftTargets(draft: DraftFnRecord, draftIds: Set<string>): string[] {
  const targets: string[] = [];
  for (const edge of draft.edges || []) {
    const target = edgeTarget(edge);
    if (target && draftIds.has(target)) targets.push(target);
  }
  return targets;
}

/** Entry blocks have no inbound draft call, or carry entry/validation naming. */
export function blueprintColumnFor(
  draft: DraftFnRecord,
  hasIncomingDraftCall: boolean
): Exclude<BlueprintColumn, 'schema'> {
  if (ENTRY_NAME.test(draft.name)) return 'entry';
  if (SERVICE_NAME.test(draft.name)) return 'service';
  if (!hasIncomingDraftCall) return 'entry';
  return 'service';
}

function stableOrderByBarycenter(
  ids: string[],
  connections: Map<string, Set<string>>,
  reference: Map<string, number>
): string[] {
  const original = new Map(ids.map((id, index) => [id, index]));
  return [...ids].sort((left, right) => {
    const score = (id: string) => {
      const neighbours = connections.get(id);
      if (!neighbours || neighbours.size === 0) return Number.POSITIVE_INFINITY;
      let total = 0;
      let count = 0;
      for (const neighbour of neighbours) {
        const index = reference.get(neighbour);
        if (index === undefined) continue;
        total += index;
        count += 1;
      }
      return count ? total / count : Number.POSITIVE_INFINITY;
    };
    const difference = score(left) - score(right);
    if (!Number.isFinite(difference) || difference === 0) {
      return (original.get(left) ?? 0) - (original.get(right) ?? 0);
    }
    return difference;
  });
}

function indexOf(ids: string[]): Map<string, number> {
  return new Map(ids.map((id, index) => [id, index]));
}

/**
 * Deterministic left-to-right Blueprint layout: validation/entry drafts, then
 * service drafts in dependency order, then schemas. Vertical order is refined by
 * a few barycenter sweeps over the real edges, so connected blocks line up and
 * the canvas reads top-to-bottom instead of crossing itself.
 */
export function layoutBlueprintSwimlanes(
  drafts: DraftFnRecord[],
  schemas: SchemaRecord[]
): BlueprintSwimlanes {
  const draftIds = new Set(drafts.map((draft) => draft.id));
  const incoming = new Map<string, number>();
  const draftEdges = new Map<string, Set<string>>();
  const draftIncoming = new Map<string, Set<string>>();
  for (const draft of drafts) {
    for (const target of draftTargets(draft, draftIds)) {
      incoming.set(target, (incoming.get(target) ?? 0) + 1);
      const out = draftEdges.get(draft.id) ?? new Set<string>();
      out.add(target);
      draftEdges.set(draft.id, out);
      const into = draftIncoming.get(target) ?? new Set<string>();
      into.add(draft.id);
      draftIncoming.set(target, into);
    }
  }

  const entry = drafts
    .filter((draft) => blueprintColumnFor(draft, (incoming.get(draft.id) ?? 0) > 0) === 'entry')
    .map((draft) => draft.id);
  const service = drafts
    .filter((draft) => blueprintColumnFor(draft, (incoming.get(draft.id) ?? 0) > 0) === 'service')
    .map((draft) => draft.id);

  // Which schemas each draft touches; used for the vertical barycenter.
  const draftToSchema = new Map<string, Set<string>>();
  const schemaToDraft = new Map<string, Set<string>>();
  const schemaIds = new Set(schemas.map((schema) => schema.id));
  for (const draft of drafts) {
    for (const edge of draft.edges || []) {
      const target = edgeTarget(edge);
      if (!schemaIds.has(target)) continue;
      const out = draftToSchema.get(draft.id) ?? new Set<string>();
      out.add(target);
      draftToSchema.set(draft.id, out);
      const into = schemaToDraft.get(target) ?? new Set<string>();
      into.add(draft.id);
      schemaToDraft.set(target, into);
    }
  }

  const schemaToSchema = new Map<string, Set<string>>();
  for (const schema of schemas) {
    const links = new Set<string>();
    for (const relation of schema.relations || []) {
      const target = String(relation.targetSchemaId ?? '').trim();
      if (target && schemaIds.has(target)) links.add(target);
    }
    schemaToSchema.set(schema.id, links);
  }

  let columnEntry = entry;
  let columnService = service;
  let columnSchema = schemas.map((schema) => schema.id);

  // Four sweeps are enough for a bounded scope and stay deterministic.
  for (let pass = 0; pass < 4; pass += 1) {
    columnEntry = stableOrderByBarycenter(
      columnEntry,
      draftEdges,
      indexOf(columnService)
    );
    columnService = stableOrderByBarycenter(
      columnService,
      draftIncoming,
      indexOf(columnEntry)
    );
    const schemaReference = indexOf(columnService);
    const entryReference = indexOf(columnEntry);
    const merged = new Map<string, Set<string>>();
    for (const schemaId of columnSchema) {
      const neighbours = new Set<string>(schemaToDraft.get(schemaId) ?? []);
      for (const neighbour of schemaToSchema.get(schemaId) ?? []) neighbours.add(neighbour);
      merged.set(schemaId, neighbours);
    }
    columnSchema = stableOrderByBarycenter(columnSchema, merged, schemaReference);
    // A relation-only schema still follows the entry column when it has no draft.
    columnSchema = stableOrderByBarycenter(
      columnSchema,
      schemaToSchema,
      indexOf(columnSchema)
    );
    // Keep the entry column tie-break aware of services, without moving entries down.
    columnEntry = stableOrderByBarycenter(columnEntry, draftEdges, entryReference);
  }

  const draftPositions: Record<string, { x: number; y: number }> = {};
  const schemaPositions: Record<string, { x: number; y: number }> = {};
  const columns: Record<string, BlueprintColumn> = {};
  const rowStep = SWIMLANE_ROW_HEIGHT + SWIMLANE_ROW_GAP;

  columnEntry.forEach((id, row) => {
    draftPositions[id] = { x: SWIMLANE_PAD, y: SWIMLANE_PAD + row * rowStep };
    columns[id] = 'entry';
  });
  columnService.forEach((id, row) => {
    draftPositions[id] = {
      x: SWIMLANE_PAD + SWIMLANE_COLUMN_STEP,
      y: SWIMLANE_PAD + row * rowStep,
    };
    columns[id] = 'service';
  });
  columnSchema.forEach((id, row) => {
    schemaPositions[id] = {
      x: SWIMLANE_PAD + SWIMLANE_COLUMN_STEP * (drafts.length ? 2 : 0),
      y: SWIMLANE_PAD + row * rowStep,
    };
    columns[id] = 'schema';
  });

  const maxRows = Math.max(columnEntry.length, columnService.length, columnSchema.length);
  const maxColumn = drafts.length ? 2 : 0;
  const width = maxRows
    ? SWIMLANE_PAD * 2 +
      SWIMLANE_COLUMN_STEP * maxColumn +
      Math.max(DRAFT_CARD_WIDTH, SCHEMA_CARD_WIDTH)
    : 0;
  const height = maxRows
    ? SWIMLANE_PAD * 2 + maxRows * SWIMLANE_ROW_HEIGHT + (maxRows - 1) * SWIMLANE_ROW_GAP
    : 0;

  return {
    draftPositions,
    schemaPositions,
    columns,
    entry: columnEntry,
    service: columnService,
    schema: columnSchema,
    width,
    height,
  };
}

/** Outgoing ids reachable from the given blocks through draft edges and relations. */
export function downstreamIds(
  startIds: string[],
  drafts: DraftFnRecord[],
  schemas: SchemaRecord[]
): Set<string> {
  const adjacency = new Map<string, string[]>();
  const push = (from: string, to: string) => {
    const next = adjacency.get(from) ?? [];
    next.push(to);
    adjacency.set(from, next);
  };
  for (const draft of drafts) {
    for (const edge of draft.edges || []) {
      const target = edgeTarget(edge);
      if (target) push(draft.id, target);
    }
  }
  for (const schema of schemas) {
    for (const relation of schema.relations || []) {
      const target = String(relation.targetSchemaId ?? '').trim();
      if (target) push(schema.id, target);
    }
  }

  const seen = new Set<string>(startIds);
  const queue = [...startIds];
  while (queue.length) {
    const id = queue.shift() as string;
    for (const next of adjacency.get(id) ?? []) {
      if (seen.has(next)) continue;
      seen.add(next);
      queue.push(next);
    }
  }
  return seen;
}

/** Focus ids plus their immediate neighbours on either side of the wire. */
export function isolationIds(
  focusIds: string[],
  drafts: DraftFnRecord[],
  schemas: SchemaRecord[]
): Set<string> {
  const neighbours = new Map<string, Set<string>>();
  const connect = (left: string, right: string) => {
    const forward = neighbours.get(left) ?? new Set<string>();
    forward.add(right);
    neighbours.set(left, forward);
    const backward = neighbours.get(right) ?? new Set<string>();
    backward.add(left);
    neighbours.set(right, backward);
  };
  for (const draft of drafts) {
    for (const edge of draft.edges || []) {
      const target = edgeTarget(edge);
      if (target) connect(draft.id, target);
    }
  }
  for (const schema of schemas) {
    for (const relation of schema.relations || []) {
      const target = String(relation.targetSchemaId ?? '').trim();
      if (target) connect(schema.id, target);
    }
  }

  const result = new Set<string>(focusIds);
  for (const id of focusIds) {
    for (const neighbour of neighbours.get(id) ?? []) result.add(neighbour);
  }
  return result;
}

/** Wire family used for colour and legend text. */
export type BlueprintEdgeTone = 'calls' | 'writes' | 'reads' | 'relation';

/** Classify a freeform edge/relation verb into one stable colour family. */
export function blueprintEdgeTone(kind: string): BlueprintEdgeTone {
  const text = String(kind ?? '').trim().toLowerCase();
  if (/call|invoke/.test(text)) return 'calls';
  if (/write|create|mutate|update|delete|upsert/.test(text)) return 'writes';
  if (/read|query|load|fetch/.test(text)) return 'reads';
  return 'relation';
}

/** Tailwind text class per tone; the stroke uses `currentColor`. */
export function blueprintEdgeClass(tone: BlueprintEdgeTone): string {
  switch (tone) {
    case 'calls':
      return 'text-info';
    case 'writes':
      return 'text-warn';
    case 'reads':
      return 'text-ok';
    default:
      return 'text-muted';
  }
}

/** A verbose label is revealed only when an endpoint is focused or selected. */
export function edgeLabelRevealed(
  focusIds: string[],
  selectedIds: string[],
  from: string,
  to: string
): boolean {
  return (
    focusIds.includes(from) ||
    focusIds.includes(to) ||
    selectedIds.includes(from) ||
    selectedIds.includes(to)
  );
}
