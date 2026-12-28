import type { BlueprintFinding } from '../blueprints/blueprintCheck';
import { edgeTargetId, edgeTargetKind } from './index';
import type { DraftFnRecord, SchemaRecord } from '../types/index';

/** A draft edge resolved against the real records the scope exposes. */
export interface DraftEdgeTarget {
  /** Stable key for React lists: `draft:<id>` or `schema:<id>`. */
  key: string;
  kind: 'draft' | 'schema';
  id: string;
  name: string;
  /** Edge verbs in first-seen order, deduped case-sensitively. */
  kinds: string[];
  /** Optional freeform labels in first-seen order. */
  labels: string[];
}

function kindOf(value: unknown): string {
  return typeof value === 'string' ? value.trim() : '';
}

/**
 * Resolve every outgoing edge of a draft against schemas and peer drafts.
 * Explicit `targetKind` wins; legacy payloads without a discriminator still
 * prefer a matching draft id so older call edges keep rendering.
 */
export function resolveDraftEdgeTargets(
  draft: DraftFnRecord,
  schemas: SchemaRecord[],
  drafts: DraftFnRecord[]
): DraftEdgeTarget[] {
  const draftIndex = new Map(drafts.map((entry) => [entry.id, entry]));
  const schemaIndex = new Map(schemas.map((entry) => [entry.id, entry]));
  const targets = new Map<string, DraftEdgeTarget>();

  for (const edge of draft.edges || []) {
    const targetId = edgeTargetId(edge);
    if (!targetId) continue;
    const targetDraft = draftIndex.get(targetId);
    const targetSchema = schemaIndex.get(targetId);
    const explicit = edge.targetKind === 'schema' || edge.targetKind === 'draft' ? edge.targetKind : null;
    const kind = kindOf(edge.kind);
    if (!targetDraft && !targetSchema) continue;
    const resolvedKind: 'draft' | 'schema' =
      explicit === 'draft'
        ? targetDraft
          ? 'draft'
          : 'schema'
        : explicit === 'schema'
          ? targetSchema
            ? 'schema'
            : 'draft'
          : targetDraft
            ? 'draft'
            : 'schema';
    const key = `${resolvedKind}:${targetId}`;
    const current =
      targets.get(key) ??
      ({
        key,
        kind: resolvedKind,
        id: targetId,
        name: (resolvedKind === 'draft' ? targetDraft : targetSchema)?.name ?? targetId,
        kinds: [],
        labels: [],
      } satisfies DraftEdgeTarget);
    if (kind && !current.kinds.includes(kind)) current.kinds.push(kind);
    const label = kindOf(edge.label);
    if (label && !current.labels.includes(label)) current.labels.push(label);
    targets.set(key, current);
  }

  return [...targets.values()];
}

/**
 * Drafts whose edges point at this draft (canonical peer-draft targets plus
 * legacy draft-id-in-targetSchemaId payloads).
 */
export function incomingDrafts(
  draft: DraftFnRecord,
  drafts: DraftFnRecord[]
): DraftEdgeTarget[] {
  const callers: DraftEdgeTarget[] = [];
  for (const candidate of drafts) {
    if (candidate.id === draft.id) continue;
    for (const edge of candidate.edges || []) {
      if (edgeTargetId(edge) !== draft.id) continue;
      if (edgeTargetKind(edge) === 'schema' && edge.targetSchemaId && edge.targetSchemaId !== draft.id) {
        continue;
      }
      const kind = kindOf(edge.kind);
      const current =
        callers.find((entry) => entry.id === candidate.id) ??
        ({
          key: `draft:${candidate.id}`,
          kind: 'draft' as const,
          id: candidate.id,
          name: candidate.name,
          kinds: [],
          labels: [],
        } satisfies DraftEdgeTarget);
      if (kind && !current.kinds.includes(kind)) current.kinds.push(kind);
      const label = kindOf(edge.label);
      if (label && !current.labels.includes(label)) current.labels.push(label);
      if (!callers.some((entry) => entry.id === candidate.id)) callers.push(current);
    }
  }
  return callers;
}

/** A draft is an entry when no other draft claims to call it. */
export function isEntryDraft(draft: DraftFnRecord, drafts: DraftFnRecord[]): boolean {
  return incomingDrafts(draft, drafts).length === 0;
}

/**
 * Findings that belong to a draft card: direct draft targets, step findings
 * whose step lives on this draft, and blueprint-wide findings are excluded.
 */
export function draftFindings(
  findings: BlueprintFinding[],
  draft: DraftFnRecord
): BlueprintFinding[] {
  const stepIds = new Set((draft.steps || []).map((step) => step.id).filter(Boolean));
  return findings.filter((finding) => {
    if (finding.targetId === draft.id) return true;
    if (finding.targetKind !== 'step') return false;
    return stepIds.has(finding.targetId);
  });
}

/** Inputs with an explicit default, used by the contract table. */
export function inputsWithDefaults(
  draft: DraftFnRecord
): Array<{ id: string; name: string; fieldType: string; required: boolean; default: string }> {
  return (draft.inputs || []).map((input, index) => ({
    id: input.id || `${input.name}-${index}`,
    name: input.name,
    fieldType: input.fieldType,
    required: Boolean(input.required),
    default: kindOf(input.default),
  }));
}
