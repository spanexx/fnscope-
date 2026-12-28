import type { DraftFnRecord, EdgeTargetKind, FnSchemaEdge } from '../types/index';
import {
  DRAFT_CARD_HEIGHT,
  DRAFT_CARD_WIDTH,
  DRAFT_COLUMNS,
  DRAFT_COMPACT_HEIGHT,
  DRAFT_COMPACT_WIDTH,
  DRAFT_GAP,
  DRAFT_MAX_HEIGHT,
  DRAFT_MAX_WIDTH,
  DRAFT_MIN_HEIGHT,
  DRAFT_MIN_WIDTH,
  DRAFT_MODULE_PAD,
  clampDraftSize,
  edgeTargetId,
  edgeTargetKind,
} from './records';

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
