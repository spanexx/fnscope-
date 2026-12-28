import type { SchemaField, SchemaRecord, SchemaRelation } from '../types/index';

/** Fixed card size the Node canvas uses for schema blocks. */
export const SCHEMA_CARD_WIDTH = 224;
export const SCHEMA_CARD_HEIGHT = 112;
export const SCHEMA_MIN_WIDTH = 140;
export const SCHEMA_MIN_HEIGHT = 56;
export const SCHEMA_MAX_WIDTH = 520;
export const SCHEMA_MAX_HEIGHT = 420;
export const SCHEMA_COMPACT_WIDTH = 168;
export const SCHEMA_COMPACT_HEIGHT = 84;
export const SCHEMA_COLUMN_GAP = 150;
export const SCHEMA_ROW_GAP = 28;
export const SCHEMA_PAD = 24;
export const SCHEMA_COLUMNS = 3;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function asString(value: unknown, fallback = ''): string {
  return typeof value === 'string' ? value : fallback;
}

/** Keeps only string keys with non-empty names; values stay freeform JSON. */
export function normalizeConstraints(value: unknown): Record<string, unknown> {
  if (!isRecord(value)) return {};
  const constraints: Record<string, unknown> = {};
  for (const [rawKey, rawValue] of Object.entries(value)) {
    const key = rawKey.trim();
    if (!key) continue;
    constraints[key] = rawValue;
  }
  return constraints;
}

/** Normalizes one server schema; malformed fields and relations are dropped, not guessed. */
export function normalizeSchemaRecord(value: unknown): SchemaRecord | null {
  if (!isRecord(value)) return null;
  const name = asString(value.name).trim();
  if (!name) return null;

  const fields: SchemaField[] = [];
  for (const entry of Array.isArray(value.fields) ? value.fields : []) {
    if (!isRecord(entry)) continue;
    const fieldName = asString(entry.name).trim();
    if (!fieldName) continue;
    fields.push({
      id: asString(entry.id).trim(),
      name: fieldName,
      fieldType: asString(entry.fieldType).trim(),
      required: entry.required === true,
      constraints: normalizeConstraints(entry.constraints),
    });
  }

  const relations: SchemaRelation[] = [];
  for (const entry of Array.isArray(value.relations) ? value.relations : []) {
    if (!isRecord(entry)) continue;
    const kind = asString(entry.kind).trim();
    const target = asString(entry.targetSchemaId).trim();
    if (!kind || !target) continue;
    const label = asString(entry.label).trim();
    const sourceField = asString(entry.sourceField ?? entry.field).trim();
    relations.push({
      id: asString(entry.id).trim(),
      kind,
      targetSchemaId: target,
      ...(sourceField ? { sourceField } : {}),
      ...(label ? { label } : {}),
    });
  }

  const description = asString(value.description).trim();
  return {
    id: asString(value.id).trim(),
    name,
    ...(description ? { description } : {}),
    fields,
    relations,
  };
}

/** Starts a blank schema draft; ids stay empty so the server generates them. */
export function emptySchemaDraft(name = ''): SchemaRecord {
  return { id: '', name, fields: [], relations: [] };
}

/** Deep-copies a schema for editing so the canvas list never mutates mid-draft. */
export function draftFromSchema(schema: SchemaRecord): SchemaRecord {
  return {
    id: schema.id,
    name: schema.name,
    ...(schema.description ? { description: schema.description } : {}),
    fields: schema.fields.map((field) => ({
      ...field,
      constraints: { ...field.constraints },
    })),
    relations: schema.relations.map((relation) => ({ ...relation })),
  };
}

/**
 * Builds the wire body. Existing ids are sent verbatim; a new schema, field or
 * relation omits its id so the server assigns one, never the client.
 */
export function buildSchemaPayload(draft: SchemaRecord): Record<string, unknown> {
  const payload: Record<string, unknown> = { name: draft.name.trim() };
  if (draft.id.trim()) payload.id = draft.id.trim();
  const description = (draft.description || '').trim();
  if (description) payload.description = description;

  payload.fields = draft.fields.map((field) => {
    const built: Record<string, unknown> = {
      name: field.name.trim(),
      fieldType: field.fieldType.trim(),
      required: field.required,
    };
    if (field.id.trim()) built.id = field.id.trim();
    if (Object.keys(field.constraints).length) built.constraints = field.constraints;
    return built;
  });

  payload.relations = draft.relations.map((relation) => {
    const built: Record<string, unknown> = {
      kind: relation.kind.trim(),
      targetSchemaId: relation.targetSchemaId,
    };
    if (relation.id.trim()) built.id = relation.id.trim();
    const sourceField = (relation.sourceField || '').trim();
    if (sourceField) built.sourceField = sourceField;
    const label = (relation.label || '').trim();
    if (label) built.label = label;
    return built;
  });
  return payload;
}

/** Parses a constraint input as boolean, number, JSON or plain text. */
export function parseConstraintValue(text: string): unknown {
  const value = text.trim();
  if (!value) return '';
  if (value === 'true') return true;
  if (value === 'false') return false;
  if (/^-?\d+(\.\d+)?$/.test(value)) return Number(value);
  if (
    (value.startsWith('{') && value.endsWith('}')) ||
    (value.startsWith('[') && value.endsWith(']'))
  ) {
    try {
      return JSON.parse(value);
    } catch {
      return value;
    }
  }
  return value;
}

/** Returns a new constraint map with one key set or removed. */
export function withConstraint(
  constraints: Record<string, unknown>,
  key: string,
  value: unknown
): Record<string, unknown> {
  const next = { ...constraints };
  const name = key.trim();
  if (!name) return next;
  if (value === undefined || value === '') delete next[name];
  else next[name] = value;
  return next;
}

/** Formats a 409 body as `Wallet (rel_owner)` and draft lines `draft name (edgeId)`. */
export function formatSchemaReferrers(body: unknown): string[] {
  if (!isRecord(body)) return [];
  const lines: string[] = [];
  if (Array.isArray(body.referrers)) {
    for (const referrer of body.referrers) {
      if (!isRecord(referrer)) continue;
      const name = asString(referrer.name).trim();
      if (!name) continue;
      const ids = Array.isArray(referrer.relationIds)
        ? referrer.relationIds.filter((id): id is string => typeof id === 'string' && id.length > 0)
        : [];
      lines.push(ids.length ? `${name} (${ids.join(', ')})` : name);
    }
  }
  // A draft edge blocks the delete too; name the draft and its edge ids so the
  // author can find the wire on the canvas.
  if (Array.isArray(body.draftReferrers)) {
    for (const referrer of body.draftReferrers) {
      if (!isRecord(referrer)) continue;
      const name = asString(referrer.name).trim() || asString(referrer.fnId).trim();
      if (!name) continue;
      const ids = Array.isArray(referrer.edgeIds)
        ? referrer.edgeIds.filter((id): id is string => typeof id === 'string' && id.length > 0)
        : [];
      lines.push(`draft ${name}${ids.length ? ` (${ids.join(', ')})` : ''}`);
    }
  }
  return lines;
}

/** One card preview row: the field name and its freeform type. */
export interface SchemaFieldPreview {
  name: string;
  fieldType: string;
  required: boolean;
}

/** First `max` fields shown on a card; the caller renders the remainder count. */
export function schemaFieldPreview(schema: SchemaRecord, max = 3): SchemaFieldPreview[] {
  return schema.fields.slice(0, Math.max(0, max)).map((field) => ({
    name: field.name,
    fieldType: field.fieldType,
    required: field.required,
  }));
}

/** Fixed card box in scene coordinates. */
export interface SchemaBlockPosition {
  id: string;
  x: number;
  y: number;
  width: number;
  height: number;
}

/** One directional wire derived from a schema relation. */
export interface SchemaWire {
  relationId: string;
  from: string;
  to: string;
  kind: string;
  label?: string;
}

/** Deterministic wrapped grid plus the relation wires that connect it. */
export interface SchemaLayout {
  positions: Map<string, SchemaBlockPosition>;
  wires: SchemaWire[];
  width: number;
  height: number;
}

/** Saved positions keyed by schema id; missing entries get an automatic cell. */
export type SchemaPositionMap = Record<string, { x: number; y: number }>;

/** Saved footprints keyed by schema id; missing entries use the default card. */
export type SchemaSizeMap = Record<string, { width: number; height: number }>;

/** Keeps a dragged footprint inside the usable card range. */
export function clampSchemaSize(width: number, height: number): { width: number; height: number } {
  return {
    width: Math.min(SCHEMA_MAX_WIDTH, Math.max(SCHEMA_MIN_WIDTH, Math.round(width))),
    height: Math.min(SCHEMA_MAX_HEIGHT, Math.max(SCHEMA_MIN_HEIGHT, Math.round(height))),
  };
}

/** A card below either compact threshold hides its field list. */
export function isCompactSchemaSize(width: number, height: number): boolean {
  return width < SCHEMA_COMPACT_WIDTH || height < SCHEMA_COMPACT_HEIGHT;
}

function overlaps(
  left: { x: number; y: number; width: number; height: number },
  right: { x: number; y: number; width: number; height: number }
): boolean {
  return !(
    left.x + left.width + 16 <= right.x ||
    right.x + right.width + 16 <= left.x ||
    left.y + left.height + 16 <= right.y ||
    right.y + right.height + 16 <= left.y
  );
}

/**
 * Places schema cards. Saved coordinates always win; a schema without one claims
 * the first free grid cell so an external write never lands on a placed block.
 */
export function layoutSchemaBlocks(
  schemas: SchemaRecord[],
  saved: SchemaPositionMap = {},
  sizes: SchemaSizeMap = {}
): SchemaLayout {
  const positions = new Map<string, SchemaBlockPosition>();
  const occupied: Array<{ x: number; y: number; width: number; height: number }> = [];

  for (const schema of schemas) {
    const point = saved[schema.id];
    if (
      point &&
      Number.isFinite(point.x) &&
      Number.isFinite(point.y)
    ) {
      const size = sizes[schema.id]
        ? clampSchemaSize(sizes[schema.id].width, sizes[schema.id].height)
        : { width: SCHEMA_CARD_WIDTH, height: SCHEMA_CARD_HEIGHT };
      positions.set(schema.id, {
        id: schema.id,
        x: point.x,
        y: point.y,
        width: size.width,
        height: size.height,
      });
      occupied.push({ x: point.x, y: point.y, ...size });
    }
  }

  const columns = Math.max(1, Math.min(SCHEMA_COLUMNS, schemas.length));
  for (const schema of schemas) {
    if (positions.has(schema.id)) continue;
    let placed = false;
    for (let index = 0; index < schemas.length + 12 && !placed; index += 1) {
      const candidate = {
        x: SCHEMA_PAD + (index % columns) * (SCHEMA_CARD_WIDTH + SCHEMA_COLUMN_GAP),
        y: SCHEMA_PAD + Math.floor(index / columns) * (SCHEMA_CARD_HEIGHT + SCHEMA_ROW_GAP),
        width: SCHEMA_CARD_WIDTH,
        height: SCHEMA_CARD_HEIGHT,
      };
      if (occupied.some((entry) => overlaps(candidate, entry))) continue;
      positions.set(schema.id, { id: schema.id, ...candidate });
      occupied.push(candidate);
      placed = true;
    }
    if (!placed) {
      const fallback = {
        x: SCHEMA_PAD,
        y: SCHEMA_PAD + occupied.length * (SCHEMA_CARD_HEIGHT + SCHEMA_ROW_GAP),
        width: SCHEMA_CARD_WIDTH,
        height: SCHEMA_CARD_HEIGHT,
      };
      positions.set(schema.id, { id: schema.id, ...fallback });
      occupied.push(fallback);
    }
  }

  const width = Math.max(
    SCHEMA_CARD_WIDTH + SCHEMA_PAD * 2,
    ...occupied.map((entry) => entry.x + entry.width + SCHEMA_PAD)
  );
  const height = Math.max(
    SCHEMA_CARD_HEIGHT + SCHEMA_PAD * 2,
    ...occupied.map((entry) => entry.y + entry.height + SCHEMA_PAD)
  );

  const wires: SchemaWire[] = [];
  for (const schema of schemas) {
    for (const relation of schema.relations) {
      if (!positions.has(relation.targetSchemaId)) continue;
      wires.push({
        relationId: relation.id,
        from: schema.id,
        to: relation.targetSchemaId,
        kind: relation.kind,
        ...(relation.label ? { label: relation.label } : {}),
      });
    }
  }
  return { positions, wires, width, height };
}

/** True when two normalized schema lists are byte-identical, so a poll can skip a write. */
export function schemaListsEqual(left: SchemaRecord[], right: SchemaRecord[]): boolean {
  return JSON.stringify(left) === JSON.stringify(right);
}

export const CONSTRAINT_PRESETS = ['unique', 'min', 'max', 'default', 'pattern', 'enum'] as const;
export type ConstraintPreset = (typeof CONSTRAINT_PRESETS)[number];

/** Compact pill text: a bare `unique`, or `key: value` with JSON for structured values. */
export function constraintPillLabel(key: string, value: unknown): string {
  if (key === 'unique' && value === true) return 'unique';
  if (value === undefined || value === '') return key;
  const text = typeof value === 'string' ? value : JSON.stringify(value);
  return `${key}: ${text}`;
}

/** Parses the scalar preset inputs; enum values come from the JSON explorer instead. */
export function parsePresetValue(preset: Exclude<ConstraintPreset, 'unique' | 'enum'>, text: string): unknown {
  const value = text.trim();
  if (preset === 'min' || preset === 'max') {
    if (!value || !Number.isFinite(Number(value))) {
      throw new Error(`${preset} must be a number`);
    }
    return Number(value);
  }
  if (!value) throw new Error(`${preset} must not be empty`);
  return parseConstraintValue(value);
}

/** How a candidate connection should be presented before a drop. */
export type ConnectionVerdict = 'valid' | 'warning' | 'invalid';

/** One live drop-target evaluation. */
export interface ConnectionCheck {
  verdict: ConnectionVerdict;
  reason: string;
}

/**
 * Evaluates a candidate relation. A duplicate `(source, target, kind)` is blocked;
 * self, inverse and missing-identifier targets are allowed with a hint. `kind` may
 * be empty while a new wire is dragged and the kind is still unchosen.
 */
export function checkConnection(
  source: SchemaRecord,
  target: SchemaRecord,
  kind: string,
  ignoreRelationId?: string
): ConnectionCheck {
  const trimmedKind = kind.trim();
  if (trimmedKind) {
    const duplicate = source.relations.some(
      (relation) =>
        relation.id !== ignoreRelationId &&
        relation.targetSchemaId === target.id &&
        relation.kind.trim() === trimmedKind
    );
    if (duplicate) {
      return {
        verdict: 'invalid',
        reason: `Duplicate ${trimmedKind} relation`,
      };
    }
  }

  const reasons: string[] = [];
  if (source.id === target.id) reasons.push('Self-relation');
  else {
    const inverse = target.relations.some(
      (relation) =>
        relation.targetSchemaId === source.id &&
        (relation.kind === 'belongsTo' || relation.kind === 'hasOne')
    );
    if (inverse) reasons.push(`Inverse of ${target.name} → ${source.name}`);
  }
  if (!target.fields.length) reasons.push('Target schema has no fields yet');
  else if (!target.fields.some((field) => field.name.trim().toLowerCase() === 'id')) {
    reasons.push('Target schema has no id field');
  }

  if (reasons.length) return { verdict: 'warning', reason: reasons.join(' · ') };
  return { verdict: 'valid', reason: 'Connection is valid' };
}
