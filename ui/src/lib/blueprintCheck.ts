import { updateDraft, updateSchema } from '../api';
import type { DraftFnRecord, SchemaRecord, ScopeDescriptor } from './types';

/** One severity shared by the checker, the HTTP body and the card badges. */
export type BlueprintSeverity = 'error' | 'warning' | 'info';

/** A complete PUT body for the existing schema or draft route; never partial. */
export interface BlueprintPatch {
  resource: 'schema' | 'draft';
  /** Schema id or draft fn id. */
  id: string;
  body: Record<string, unknown>;
}

/** One deterministic audit result for a stable target id. */
export interface BlueprintFinding {
  id: string;
  severity: BlueprintSeverity;
  rule: string;
  targetId: string;
  targetKind: string;
  message: string;
  patch?: BlueprintPatch;
}

/** How much of the blueprint a check actually read. */
export interface BlueprintChecked {
  schemas: number;
  drafts: number;
  edges: number;
  rules: number;
}

/** The read-only payload of POST /api/scopes/{id}/blueprint/check. */
export interface BlueprintCheckResult {
  findings: BlueprintFinding[];
  checked: BlueprintChecked;
}

const SEVERITIES: BlueprintSeverity[] = ['error', 'warning', 'info'];

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function asString(value: unknown, fallback = ''): string {
  return typeof value === 'string' ? value : fallback;
}

function asCount(value: unknown): number {
  return typeof value === 'number' && Number.isFinite(value) && value >= 0
    ? Math.floor(value)
    : 0;
}

function asSeverity(value: unknown): BlueprintSeverity | null {
  const text = asString(value).trim().toLowerCase();
  return SEVERITIES.includes(text as BlueprintSeverity)
    ? (text as BlueprintSeverity)
    : null;
}

/** A malformed or partial body must not reach the callers as a typed result. */
function normalizePatch(value: unknown): BlueprintPatch | undefined {
  if (!isRecord(value)) return undefined;
  const resource = asString(value.resource).trim().toLowerCase();
  const id = asString(value.id).trim();
  if ((resource !== 'schema' && resource !== 'draft') || !id || !isRecord(value.body)) {
    return undefined;
  }
  return { resource, id, body: value.body };
}

function normalizeFinding(value: unknown): BlueprintFinding | null {
  if (!isRecord(value)) return null;
  const id = asString(value.id).trim();
  const severity = asSeverity(value.severity);
  const rule = asString(value.rule).trim();
  const targetKind = asString(value.targetKind).trim();
  const message = asString(value.message).trim();
  // Every field the panel renders is required; a finding without one is dropped.
  if (!id || !severity || !rule || !targetKind || !message) return null;
  const patch = normalizePatch(value.patch);
  return {
    id,
    severity,
    rule,
    targetId: asString(value.targetId).trim(),
    targetKind,
    message,
    ...(patch ? { patch } : {}),
  };
}

/**
 * Validate the additive check payload instead of trusting it. Malformed findings
 * are dropped and missing counts read as zero, so the panel never renders a lie.
 */
export function normalizeBlueprintCheck(value: unknown): BlueprintCheckResult {
  const record = isRecord(value) ? value : {};
  const findings: BlueprintFinding[] = [];
  const seen = new Set<string>();
  for (const entry of Array.isArray(record.findings) ? record.findings : []) {
    const finding = normalizeFinding(entry);
    if (!finding || seen.has(finding.id)) continue;
    seen.add(finding.id);
    findings.push(finding);
  }

  const checked = isRecord(record.checked) ? record.checked : {};
  return {
    findings,
    checked: {
      schemas: asCount(checked.schemas),
      drafts: asCount(checked.drafts),
      edges: asCount(checked.edges),
      rules: asCount(checked.rules),
    },
  };
}

/** Ascending sort key: the worst severity is 0 so sorting puts it first. */
export function severityRank(severity: BlueprintSeverity): number {
  const index = SEVERITIES.indexOf(severity);
  return index === -1 ? SEVERITIES.length : index;
}

/** Deterministic order shared with the server: severity, then target, then rule. */
export function sortFindings(findings: BlueprintFinding[]): BlueprintFinding[] {
  return [...findings].sort(
    (left, right) =>
      severityRank(left.severity) - severityRank(right.severity) ||
      left.targetId.localeCompare(right.targetId) ||
      left.rule.localeCompare(right.rule)
  );
}

/**
 * Resolve the canvas card a finding belongs to. Field and step findings name a
 * child id, so the owning schema or draft is looked up in the loaded lists.
 */
export function findingCardId(
  finding: BlueprintFinding,
  schemas: SchemaRecord[],
  drafts: DraftFnRecord[]
): string | null {
  switch (finding.targetKind) {
    case 'schema':
      return finding.targetId || null;
    case 'draft':
      return finding.targetId || null;
    case 'field': {
      const owner = schemas.find((schema) =>
        schema.fields.some((field) => field.id === finding.targetId)
      );
      return owner ? owner.id : null;
    }
    case 'step': {
      const owner = drafts.find((draft) =>
        draft.steps.some((step) => step.id === finding.targetId)
      );
      return owner ? owner.id : null;
    }
    default:
      // `blueprint` findings have no card; unknown kinds are ignored, not guessed.
      return null;
  }
}

/** Worst severity per card, so one badge never hides a worse neighbour finding. */
export function mergeSeverities(
  findings: BlueprintFinding[],
  schemas: SchemaRecord[],
  drafts: DraftFnRecord[]
): Record<string, BlueprintSeverity> {
  const merged: Record<string, BlueprintSeverity> = {};
  for (const finding of findings) {
    const cardId = findingCardId(finding, schemas, drafts);
    if (!cardId) continue;
    const current = merged[cardId];
    if (!current || severityRank(finding.severity) < severityRank(current)) {
      merged[cardId] = finding.severity;
    }
  }
  return merged;
}

/**
 * Apply one deterministic patch through the existing write route. The check route
 * is read-only; the UI is the only surface that writes, and only on a user click.
 */
export async function applyPatch(
  patch: BlueprintPatch,
  scope: ScopeDescriptor
): Promise<void> {
  if (patch.resource === 'schema') {
    await updateSchema(scope, patch.id, patch.body);
    return;
  }
  if (patch.resource === 'draft') {
    await updateDraft(scope, patch.id, patch.body);
    return;
  }
  throw new Error(`Unsupported blueprint patch resource: ${String(patch.resource)}`);
}
