/**
 * Project type/model definitions (schema 21). Kept separate from Blueprint
 * schemas and cross-linked by normalized name.
 */
import { typeKey } from './typeLinks';
import type { SchemaField, SchemaRecord } from './types';

/** One project-owned type/model definition. */
export interface TypeDefinition {
  id: string;
  name: string;
  kind: string;
  description?: string;
  fields: SchemaField[];
  definition?: string;
  sourceFile?: string;
  origin?: string;
  createdAt?: string;
  updatedAt?: string;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function text(value: unknown): string {
  return typeof value === 'string' ? value.trim() : '';
}

function normalizeField(value: unknown): SchemaField | null {
  if (!isRecord(value)) return null;
  const name = text(value.name);
  if (!name) return null;
  const fieldType = text(value.fieldType) || text(value.type) || 'any';
  const id = text(value.id) || `field-${name}`;
  return {
    id,
    name,
    fieldType,
    required: value.required === true,
    constraints: isRecord(value.constraints) ? value.constraints : {},
  };
}

/** Validates one type definition from route or JSON input. */
export function normalizeTypeDefinition(value: unknown): TypeDefinition | null {
  const raw = isRecord(value) && isRecord(value.type) ? value.type : value;
  if (!isRecord(raw)) return null;
  const name = text(raw.name);
  if (!name) return null;
  const fields = Array.isArray(raw.fields)
    ? raw.fields.map(normalizeField).filter((field): field is SchemaField => Boolean(field))
    : [];
  return {
    id: text(raw.id),
    name,
    kind: text(raw.kind) || 'model',
    ...(text(raw.description) ? { description: text(raw.description) } : {}),
    fields,
    ...(text(raw.definition) ? { definition: text(raw.definition) } : {}),
    ...(text(raw.sourceFile) ? { sourceFile: text(raw.sourceFile) } : {}),
    origin: text(raw.origin) || 'authored',
    ...(text(raw.createdAt) ? { createdAt: text(raw.createdAt) } : {}),
    ...(text(raw.updatedAt) ? { updatedAt: text(raw.updatedAt) } : {}),
  };
}

/** Normalizes a `GET /types` response. */
export function normalizeTypeList(value: unknown): TypeDefinition[] {
  const list = isRecord(value) && Array.isArray(value.types) ? value.types : [];
  return list
    .map(normalizeTypeDefinition)
    .filter((entry): entry is TypeDefinition => Boolean(entry));
}

/** Parses a fields textarea: one `name: type`, `name?: type` or `name` per line. */
export function parseTypeFields(textValue: string): SchemaField[] {
  const out: SchemaField[] = [];
  const seen = new Set<string>();
  for (const rawLine of textValue.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith('#')) continue;
    const colon = line.indexOf(':');
    let rawName = colon >= 0 ? line.slice(0, colon).trim() : line;
    const fieldType = colon >= 0 ? line.slice(colon + 1).trim() || 'any' : 'any';
    let required = true;
    if (rawName.endsWith('?')) {
      required = false;
      rawName = rawName.slice(0, -1).trim();
    }
    if (!rawName) continue;
    const key = rawName.toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    out.push({
      id: `field-${out.length + 1}`,
      name: rawName,
      fieldType,
      required,
      constraints: {},
    });
  }
  return out;
}

/** Renders fields back into the editable textarea format. */
export function typeFieldsText(fields: SchemaField[]): string {
  return fields
    .map((field) => `${field.name}${field.required ? '' : '?'}: ${field.fieldType}`)
    .join('\n');
}

/** Matching Blueprint schema for a type by normalized name, or null. */
export function matchingSchemaForType(
  definition: Pick<TypeDefinition, 'name'>,
  schemas: Pick<SchemaRecord, 'id' | 'name'>[]
): Pick<SchemaRecord, 'id' | 'name'> | null {
  const key = typeKey(definition.name);
  if (!key) return null;
  return schemas.find((schema) => typeKey(schema.name) === key) ?? null;
}

/** One-line summary for folded type rows. */
export function typeSummary(definition: TypeDefinition): string {
  const fields = definition.fields.length;
  const bits = [`${definition.kind}`, fields === 1 ? '1 field' : `${fields} fields`];
  if (definition.description) bits.push(definition.description);
  else if (definition.definition) bits.push(definition.definition);
  return bits.join(' · ');
}
