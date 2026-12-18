/**
 * Resolves a freeform parameter/return type label to a real schema or draft in
 * the current scope so type badges can open the referenced block.
 */

export interface TypeLinkSchema {
  id: string;
  name: string;
}

export interface TypeLinkDraft {
  id: string;
  name: string;
}

export type TypeLinkTarget =
  | { kind: 'schema'; id: string; label: string }
  | { kind: 'draft'; id: string; label: string };

const WRAPPER = /^(?:Array|ReadonlyArray|Promise|Partial|Required|Readonly|Nullable|Option|Optional|Maybe|Vec|List|Set|Collection|Iterable)\s*<(.+)>$/i;
const MAP_WRAPPER = /^(?:Map|Record|Dictionary)\s*<.+,(.+)>$/i;

/** Canonical key ignoring case, spaces, underscores and punctuation. */
export function typeKey(value: string): string {
  return value.toLowerCase().replace(/[^a-z0-9]/g, '');
}

/** Splits a type expression into atomic candidate names. */
export function typeCandidates(typeText: string): string[] {
  const out: string[] = [];
  const seen = new Set<string>();
  const push = (raw: string) => {
    const trimmed = raw.trim();
    if (!trimmed) return;
    const key = typeKey(trimmed);
    if (!key || seen.has(key)) return;
    seen.add(key);
    out.push(trimmed);
  };
  const visit = (raw: string, depth: number) => {
    let text = raw.trim();
    if (!text || depth > 6) return;
    text = text.replace(/\?+$/, '').replace(/!+$/, '').trim();
    // Top-level union/intersection members.
    const parts = splitTopLevel(text);
    if (parts.length > 1) {
      for (const part of parts) visit(part, depth + 1);
      return;
    }
    // Array suffix: `reservation[]`.
    if (text.endsWith('[]')) {
      visit(text.slice(0, -2), depth + 1);
      return;
    }
    const map = MAP_WRAPPER.exec(text);
    if (map) {
      visit(map[1], depth + 1);
      return;
    }
    const wrapper = WRAPPER.exec(text);
    if (wrapper) {
      visit(wrapper[1], depth + 1);
      return;
    }
    // Inline object type `{ ... }` and quoted literal types have no block.
    if (text.startsWith('{') || text.startsWith('[') || text.startsWith('"') || text.startsWith("'")) {
      return;
    }
    push(text);
  };
  visit(typeText, 0);
  return out;
}

function splitTopLevel(text: string): string[] {
  const parts: string[] = [];
  let depth = 0;
  let start = 0;
  for (let i = 0; i < text.length; i += 1) {
    const ch = text[i];
    if (ch === '<' || ch === '(' || ch === '{' || ch === '[') depth += 1;
    else if (ch === '>' || ch === ')' || ch === '}' || ch === ']') depth = Math.max(0, depth - 1);
    else if (ch === '|' || ch === '&') {
      if (depth === 0) {
        parts.push(text.slice(start, i));
        start = i + 1;
      }
    }
  }
  parts.push(text.slice(start));
  return parts.map((part) => part.trim()).filter(Boolean);
}

function findKey<T extends { id: string; name: string }>(items: T[], key: string, raw: string): T | null {
  const exactId = items.find((item) => item.id === raw);
  if (exactId) return exactId;
  const exactName = items.find((item) => item.name === raw);
  if (exactName) return exactName;
  if (!key) return null;
  return (
    items.find((item) => typeKey(item.id) === key) ??
    items.find((item) => typeKey(item.name) === key) ??
    null
  );
}

/**
 * Returns the schema or draft a type label refers to, or null when the label
 * is primitive, inline or unmatched. Schemas win over drafts on a tie.
 */
export function resolveTypeLink(
  typeText: string,
  schemas: TypeLinkSchema[],
  drafts: TypeLinkDraft[] = []
): TypeLinkTarget | null {
  for (const candidate of typeCandidates(typeText)) {
    const key = typeKey(candidate);
    const schema = findKey(schemas, key, candidate);
    if (schema) return { kind: 'schema', id: schema.id, label: schema.name || schema.id };
    const draft = findKey(drafts, key, candidate);
    if (draft) return { kind: 'draft', id: draft.id, label: draft.name || draft.id };
  }
  return null;
}
