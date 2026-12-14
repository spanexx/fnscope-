import type {
  DraftFnInput,
  DraftFnRecord,
  DraftFnStep,
  EdgeTargetKind,
  FnSchemaEdge,
} from './types';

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

/** Keeps a dragged footprint inside the usable card range. */
export function clampDraftSize(width: number, height: number): { width: number; height: number } {
  return {
    width: Math.min(DRAFT_MAX_WIDTH, Math.max(DRAFT_MIN_WIDTH, Math.round(width))),
    height: Math.min(DRAFT_MAX_HEIGHT, Math.max(DRAFT_MIN_HEIGHT, Math.round(height))),
  };
}

/** A card below either compact threshold hides its input/step preview. */
export function isCompactDraftSize(width: number, height: number): boolean {
  return width < DRAFT_COMPACT_WIDTH || height < DRAFT_COMPACT_HEIGHT;
}

/** How a candidate edge should be presented before it is saved. */
export type DraftEdgeVerdict = 'valid' | 'warning' | 'invalid';

/** One live edge-drop evaluation. */
export interface DraftEdgeCheck {
  verdict: DraftEdgeVerdict;
  reason?: string;
}

function sameEdgeLabel(left: string | undefined, right: string | undefined): boolean {
  return (left || '').trim() === (right || '').trim();
}

/**
 * Evaluates a candidate edge. A missing target or kind cannot be saved; a second
 * edge with the same target, kind and label on the same draft is only a warning
 * so the user can still choose to keep a freeform duplicate.
 */
export function checkDraftEdge(
  drafts: DraftFnRecord[],
  draftId: string,
  targetSchemaId: string,
  kind: string,
  label: string,
  editingEdgeId?: string,
  targetKind: EdgeTargetKind = 'schema'
): DraftEdgeCheck {
  const target = targetSchemaId.trim();
  if (!target) {
    return {
      verdict: 'invalid',
      reason: targetKind === 'draft' ? 'Choose a target draft' : 'Choose a target schema',
    };
  }
  const trimmedKind = kind.trim();
  if (!trimmedKind) return { verdict: 'invalid', reason: 'Choose an edge kind' };

  const draft = drafts.find((entry) => entry.id === draftId);
  if (draft) {
    const duplicate = draft.edges.some(
      (edge) =>
        edge.id !== editingEdgeId &&
        edgeTargetKind(edge) === targetKind &&
        edgeTargetId(edge) === target &&
        edge.kind.trim() === trimmedKind &&
        sameEdgeLabel(edge.label, label)
    );
    if (duplicate) {
      return {
        verdict: 'warning',
        reason: `Duplicate ${trimmedKind} edge to this ${targetKind}`,
      };
    }
  }

  return { verdict: 'valid' };
}

/** Card wire caption: `reads`, or `reads · owner` when a freeform label exists. */
export function draftEdgeLabel(edge: FnSchemaEdge): string {
  const kind = edge.kind.trim();
  const label = (edge.label || '').trim();
  return label ? `${kind} · ${label}` : kind;
}

/** Fixed card box in scene coordinates. */
export interface DraftBlockPosition {
  id: string;
  x: number;
  y: number;
  width: number;
  height: number;
}

/** One labelled container drawn behind every draft that shares a module. */
export interface DraftModuleBox {
  name: string;
  rect: { x: number; y: number; width: number; height: number };
}

/** Deterministic wrapped grid plus the module containers around it. */
export interface DraftLayout {
  positions: Map<string, DraftBlockPosition>;
  modules: DraftModuleBox[];
  width: number;
  height: number;
}

/** Saved positions keyed by draft id; missing entries get an automatic cell. */
export type DraftPositionMap = Record<string, { x: number; y: number }>;

/** Saved footprints keyed by draft id; missing entries use the default card. */
export type DraftSizeMap = Record<string, { width: number; height: number }>;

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

/** Non-empty module groups in first-seen order; drafts without a module are skipped. */
export function moduleGroups(drafts: DraftFnRecord[]): Array<{ name: string; drafts: DraftFnRecord[] }> {
  const groups = new Map<string, DraftFnRecord[]>();
  for (const draft of drafts) {
    const name = (draft.module || '').trim();
    if (!name) continue;
    const existing = groups.get(name);
    if (existing) existing.push(draft);
    else groups.set(name, [draft]);
  }
  return [...groups.entries()].map(([name, members]) => ({ name, drafts: members }));
}

/**
 * Places draft cards. Saved coordinates always win; a draft without one claims
 * the first free grid cell so an external write never lands on a placed block.
 * Drafts sharing a module get one labelled container padded around their cards.
 */
export function layoutDraftBlocks(
  drafts: DraftFnRecord[],
  savedPositions: DraftPositionMap = {},
  savedSizes: DraftSizeMap = {}
): DraftLayout {
  const positions = new Map<string, DraftBlockPosition>();
  const occupied: Array<{ x: number; y: number; width: number; height: number }> = [];

  for (const draft of drafts) {
    const point = savedPositions[draft.id];
    if (point && Number.isFinite(point.x) && Number.isFinite(point.y)) {
      const size = savedSizes[draft.id]
        ? clampDraftSize(savedSizes[draft.id].width, savedSizes[draft.id].height)
        : { width: DRAFT_CARD_WIDTH, height: DRAFT_CARD_HEIGHT };
      positions.set(draft.id, {
        id: draft.id,
        x: point.x,
        y: point.y,
        width: size.width,
        height: size.height,
      });
      occupied.push({ x: point.x, y: point.y, ...size });
    }
  }

  const columns = Math.max(1, Math.min(DRAFT_COLUMNS, drafts.length));
  for (const draft of drafts) {
    if (positions.has(draft.id)) continue;
    let placed = false;
    for (let index = 0; index < drafts.length + 12 && !placed; index += 1) {
      const candidate = {
        x: DRAFT_GAP + (index % columns) * (DRAFT_CARD_WIDTH + DRAFT_GAP),
        y: DRAFT_GAP + Math.floor(index / columns) * (DRAFT_CARD_HEIGHT + DRAFT_GAP),
        width: DRAFT_CARD_WIDTH,
        height: DRAFT_CARD_HEIGHT,
      };
      if (occupied.some((entry) => overlaps(candidate, entry))) continue;
      positions.set(draft.id, { id: draft.id, ...candidate });
      occupied.push(candidate);
      placed = true;
    }
    if (!placed) {
      const fallback = {
        x: DRAFT_GAP,
        y: DRAFT_GAP + occupied.length * (DRAFT_CARD_HEIGHT + DRAFT_GAP),
        width: DRAFT_CARD_WIDTH,
        height: DRAFT_CARD_HEIGHT,
      };
      positions.set(draft.id, { id: draft.id, ...fallback });
      occupied.push(fallback);
    }
  }

  const modules: DraftModuleBox[] = [];
  for (const group of moduleGroups(drafts)) {
    const boxes = group.drafts
      .map((draft) => positions.get(draft.id))
      .filter((box): box is DraftBlockPosition => Boolean(box));
    if (!boxes.length) continue;
    const left = Math.min(...boxes.map((box) => box.x));
    const top = Math.min(...boxes.map((box) => box.y));
    const right = Math.max(...boxes.map((box) => box.x + box.width));
    const bottom = Math.max(...boxes.map((box) => box.y + box.height));
    modules.push({
      name: group.name,
      rect: {
        x: left - DRAFT_MODULE_PAD,
        y: top - DRAFT_MODULE_PAD,
        width: right - left + DRAFT_MODULE_PAD * 2,
        height: bottom - top + DRAFT_MODULE_PAD * 2,
      },
    });
  }

  const width = Math.max(
    DRAFT_CARD_WIDTH + DRAFT_GAP * 2,
    ...occupied.map((entry) => entry.x + entry.width + DRAFT_GAP),
    ...modules.map((module) => module.rect.x + module.rect.width + DRAFT_GAP)
  );
  const height = Math.max(
    DRAFT_CARD_HEIGHT + DRAFT_GAP * 2,
    ...occupied.map((entry) => entry.y + entry.height + DRAFT_GAP),
    ...modules.map((module) => module.rect.y + module.rect.height + DRAFT_GAP)
  );

  return { positions, modules, width, height };
}
