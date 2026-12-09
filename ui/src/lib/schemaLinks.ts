/**
 * Scanned function→schema touchpoints, normalized for every canvas view.
 * Links are derived data from the last scan; the UI never edits them.
 */
export type SchemaLinkKind = 'reads' | 'writes' | 'creates' | 'deletes' | string;

export interface FunctionSchemaLink {
  fnId: string;
  schemaId: string;
  kind: SchemaLinkKind;
}

/** Strongest verb first: a delete outranks a create, a create outranks a write. */
const KIND_RANK: Record<string, number> = {
  deletes: 0,
  creates: 1,
  writes: 2,
  reads: 3,
};

/** Kinds the scanner emits; freeform kinds still render, just after the known ones. */
const UNKNOWN_RANK = Object.keys(KIND_RANK).length;

const KIND_LABEL: Record<string, string> = {
  deletes: 'DELETES',
  creates: 'CREATES',
  writes: 'WRITES',
  reads: 'READS',
};

function asKind(value: unknown): string {
  return typeof value === 'string' ? value.trim().toLowerCase() : '';
}

/** Lower numbers are stronger; unknown freeform kinds sort last but stay visible. */
export function kindRank(kind: SchemaLinkKind): number {
  const key = asKind(kind);
  return Object.prototype.hasOwnProperty.call(KIND_RANK, key) ? KIND_RANK[key] : UNKNOWN_RANK;
}

/** Short uppercase chip text; an unknown kind keeps its own trimmed spelling. */
export function kindLabel(kind: SchemaLinkKind): string {
  const key = asKind(kind);
  return KIND_LABEL[key] ?? key.toUpperCase();
}

/**
 * Drop malformed rows and collapse duplicates to one link per function/schema pair.
 * When a scan reports several verbs for a pair, the strongest kind wins.
 */
export function normalizeSchemaLinks(value: unknown): FunctionSchemaLink[] {
  if (!Array.isArray(value)) return [];
  const strongest = new Map<string, FunctionSchemaLink>();
  for (const entry of value) {
    if (typeof entry !== 'object' || entry === null || Array.isArray(entry)) continue;
    const raw = entry as Record<string, unknown>;
    const fnId = typeof raw.fnId === 'string' ? raw.fnId.trim() : '';
    const schemaId = typeof raw.schemaId === 'string' ? raw.schemaId.trim() : '';
    const kind = asKind(raw.kind);
    if (!fnId || !schemaId || !kind) continue;
    const key = `${fnId}\u0000${schemaId}`;
    const current = strongest.get(key);
    if (!current || kindRank(kind) < kindRank(current.kind)) {
      strongest.set(key, { fnId, schemaId, kind });
    }
  }
  return [...strongest.values()];
}

/** Every link that touches one schema, in the order the scan returned them. */
export function linksForSchema(
  links: FunctionSchemaLink[] | undefined,
  schemaId: string
): FunctionSchemaLink[] {
  const id = String(schemaId ?? '').trim();
  if (!id || !Array.isArray(links)) return [];
  return links.filter((link) => link.schemaId === id);
}

/** Every link that touches one function, in the order the scan returned them. */
export function linksForFn(
  links: FunctionSchemaLink[] | undefined,
  fnId: string
): FunctionSchemaLink[] {
  const id = String(fnId ?? '').trim();
  if (!id || !Array.isArray(links)) return [];
  return links.filter((link) => link.fnId === id);
}

/** Chip summary such as `DELETES · WRITES · READS`, strongest kind first. */
export function summarizeKinds(links: FunctionSchemaLink[] | undefined): string {
  if (!Array.isArray(links) || links.length === 0) return '';
  const kinds: string[] = [];
  for (const link of links) {
    const kind = asKind(link?.kind);
    if (kind && !kinds.includes(kind)) kinds.push(kind);
  }
  kinds.sort((a, b) => kindRank(a) - kindRank(b) || a.localeCompare(b));
  return kinds.map(kindLabel).join(' \u00b7 ');
}
