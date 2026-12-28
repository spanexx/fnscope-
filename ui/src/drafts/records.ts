import type {
  DraftFnInput,
  DraftFnRecord,
  DraftFnStep,
  EdgeTargetKind,
  FnSchemaEdge,
} from '../types/index';

/** Fixed card size the Node canvas uses for draft blocks. */
export const DRAFT_CARD_WIDTH = 240;
export const DRAFT_CARD_HEIGHT = 136;
export const DRAFT_MIN_WIDTH = 160;
export const DRAFT_MIN_HEIGHT = 72;
export const DRAFT_MAX_WIDTH = 520;
export const DRAFT_MAX_HEIGHT = 460;
export const DRAFT_COMPACT_WIDTH = 180;
export const DRAFT_COMPACT_HEIGHT = 96;
/** Breathing room drawn around a module's member cards. */
export const DRAFT_MODULE_PAD = 26;
/** Space between auto-placed cards; also the canvas outer margin. */
export const DRAFT_GAP = 36;
export const DRAFT_COLUMNS = 3;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function asString(value: unknown, fallback = ''): string {
  return typeof value === 'string' ? value : fallback;
}

/** URL-safe alphabet shared by every generated draft id. */
const ID_ALPHABET = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-';

function randomSuffix(length = 12): string {
  let suffix = '';
  for (let index = 0; index < length; index += 1) {
    suffix += ID_ALPHABET[Math.floor(Math.random() * ID_ALPHABET.length)];
  }
  return suffix;
}

function newId(prefix: string): string {
  return `${prefix}_${randomSuffix()}`;
}

/** Normalizes one server draft; malformed children are dropped, never guessed. */
export function normalizeDraftRecord(value: unknown): DraftFnRecord | null {
  if (!isRecord(value)) return null;
  const name = asString(value.name).trim();
  if (!name) return null;

  const inputs: DraftFnInput[] = [];
  for (const entry of Array.isArray(value.inputs) ? value.inputs : []) {
    if (!isRecord(entry)) continue;
    const inputName = asString(entry.name).trim();
    if (!inputName) continue;
    const fallback = asString(entry.default).trim();
    inputs.push({
      id: asString(entry.id).trim(),
      name: inputName,
      fieldType: asString(entry.fieldType).trim(),
      required: entry.required === true,
      ...(fallback ? { default: fallback } : {}),
    });
  }

  const steps: DraftFnStep[] = [];
  for (const entry of Array.isArray(value.steps) ? value.steps : []) {
    if (!isRecord(entry)) continue;
    const title = asString(entry.title).trim();
    if (!title) continue;
    const detail = asString(entry.detail).trim();
    steps.push({
      id: asString(entry.id).trim(),
      title,
      ...(detail ? { detail } : {}),
    });
  }

  const errors: string[] = [];
  for (const entry of Array.isArray(value.errors) ? value.errors : []) {
    if (typeof entry !== 'string') continue;
    const trimmed = entry.trim();
    if (trimmed) errors.push(trimmed);
  }

  const edges: FnSchemaEdge[] = [];
  for (const entry of Array.isArray(value.edges) ? value.edges : []) {
    if (!isRecord(entry)) continue;
    const rawKind =
      entry.targetKind === 'schema' || entry.targetKind === 'draft' ? entry.targetKind : null;
    const targetDraftId = asString(entry.targetDraftId).trim();
    const targetSchemaId = asString(entry.targetSchemaId).trim();
    const targetId = asString(entry.targetId).trim();
    const targetKind: EdgeTargetKind =
      rawKind === 'draft' || (!rawKind && !targetId && targetDraftId && !targetSchemaId)
        ? 'draft'
        : 'schema';
    const canonicalTarget =
      targetId ||
      (targetKind === 'draft' ? targetDraftId : targetSchemaId) ||
      targetSchemaId ||
      targetDraftId;
    const kind = asString(entry.kind).trim();
    if (!canonicalTarget || !kind) continue;
    const label = asString(entry.label).trim();
    edges.push({
      id: asString(entry.id).trim(),
      fnId: asString(entry.fnId).trim(),
      ...(rawKind ? { targetKind: rawKind } : {}),
      ...(targetId ? { targetId } : {}),
      ...(targetKind === 'schema'
        ? { targetSchemaId: canonicalTarget }
        : { targetDraftId: canonicalTarget }),
      kind,
      ...(label ? { label } : {}),
    });
  }

  const moduleName = asString(value.module).trim();
  const description = asString(value.description).trim();
  const returns = asString(value.returns).trim();
  return {
    id: asString(value.id).trim(),
    kind: asString(value.kind).trim(),
    name,
    ...(moduleName ? { module: moduleName } : {}),
    ...(description ? { description } : {}),
    inputs,
    steps,
    ...(returns ? { returns } : {}),
    errors,
    edges,
  };
}

/** True when two normalized draft lists are byte-identical, so a poll can skip a write. */
export function draftsEqual(left: DraftFnRecord[], right: DraftFnRecord[]): boolean {
  return JSON.stringify(left) === JSON.stringify(right);
}

/** Starts a blank draft; the server generates the draft id on first save. */
export function emptyDraft(): DraftFnRecord {
  return {
    id: '',
    kind: 'controller',
    name: '',
    inputs: [],
    steps: [],
    errors: [],
    edges: [],
  };
}

/** One blank input row with a client id so React can key the list. */
export function newDraftInput(): DraftFnInput {
  return { id: newId('inp'), name: '', fieldType: 'string', required: false };
}

/** One blank ordered step with a stable client id. */
export function newDraftStep(): DraftFnStep {
  return { id: newId('stp'), title: '' };
}

/** Canonical target discriminator for one edge (legacy payloads default to schema). */
export function edgeTargetKind(edge: FnSchemaEdge): EdgeTargetKind {
  if (edge.targetKind === 'draft' || edge.targetKind === 'schema') return edge.targetKind;
  if (edge.targetDraftId && !edge.targetSchemaId) return 'draft';
  return 'schema';
}

/** Canonical target id for one edge, accepting every legacy alias. */
export function edgeTargetId(edge: FnSchemaEdge): string {
  const kind = edgeTargetKind(edge);
  return String(
    edge.targetId ||
      (kind === 'draft' ? edge.targetDraftId : edge.targetSchemaId) ||
      edge.targetSchemaId ||
      edge.targetDraftId ||
      ''
  ).trim();
}

/** One candidate wire; the id stays stable while the edge dialog is open. */
export function newDraftEdge(
  fnId: string,
  targetSchemaId: string,
  kind: string,
  label?: string,
  targetKind: EdgeTargetKind = 'schema'
): FnSchemaEdge {
  const trimmedLabel = (label || '').trim();
  const target = targetSchemaId.trim();
  return {
    id: newId('fse'),
    fnId: fnId.trim(),
    targetKind,
    targetId: target,
    ...(targetKind === 'draft'
      ? { targetDraftId: target }
      : { targetSchemaId: target }),
    kind: kind.trim(),
    ...(trimmedLabel ? { label: trimmedLabel } : {}),
  };
}

/**
 * Builds the wire body. Existing ids are sent verbatim; a new draft, input, step
 * or edge omits its id so the server assigns one. Every edge is stamped with
 * the owning draft id, never the stale value held by the dialog.
 */
export function buildDraftPayload(draft: DraftFnRecord): Record<string, unknown> {
  const payload: Record<string, unknown> = {
    kind: draft.kind.trim(),
    name: draft.name.trim(),
  };
  if (draft.id.trim()) payload.id = draft.id.trim();

  const moduleName = (draft.module || '').trim();
  if (moduleName) payload.module = moduleName;
  const description = (draft.description || '').trim();
  if (description) payload.description = description;

  payload.inputs = draft.inputs.map((input) => {
    const built: Record<string, unknown> = {
      name: input.name.trim(),
      fieldType: input.fieldType.trim(),
      required: input.required === true,
    };
    if (input.id.trim()) built.id = input.id.trim();
    const fallback = (input.default || '').trim();
    if (fallback) built.default = fallback;
    return built;
  });

  payload.steps = draft.steps.map((step) => {
    const built: Record<string, unknown> = { title: step.title.trim() };
    if (step.id.trim()) built.id = step.id.trim();
    const detail = (step.detail || '').trim();
    if (detail) built.detail = detail;
    return built;
  });

  const returns = (draft.returns || '').trim();
  if (returns) payload.returns = returns;

  payload.errors = draft.errors
    .map((entry) => entry.trim())
    .filter((entry) => entry.length > 0);

  payload.edges = draft.edges.map((edge) => {
    const targetKind = edgeTargetKind(edge);
    const targetId = edgeTargetId(edge);
    const built: Record<string, unknown> = {
      fnId: draft.id.trim(),
      targetKind,
      targetId,
      ...(targetKind === 'draft'
        ? { targetDraftId: targetId }
        : { targetSchemaId: targetId }),
      kind: edge.kind.trim(),
    };
    if (edge.id.trim()) built.id = edge.id.trim();
    const label = (edge.label || '').trim();
    if (label) built.label = label;
    return built;
  });

  return payload;
}

