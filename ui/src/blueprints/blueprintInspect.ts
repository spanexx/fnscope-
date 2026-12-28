/**
 * Pure helpers for the internal Blueprint inspection model (five deterministic
 * checks). Kept DOM-free so the strip, the modal, the provider and the API
 * normalizer agree on counts, filters and labels without rendering React.
 */
import { normalizeAnnotationAnchor, normalizeAnnotation, type Annotation } from '../annotations/annotations';
import { normalizeBlueprintPatch, type BlueprintPatch } from './blueprintCheck';
import type {
  BlueprintInspection,
  BlueprintIssue,
  BlueprintInspectAnnotateResult,
  BlueprintInspectFixResult,
} from '../types/index';

export type InspectionFilter = 'all' | 'error' | 'warning' | 'info';

const SEVERITIES: Array<BlueprintIssue['severity']> = ['error', 'warning', 'info'];

/** The five deterministic check families; anything else is not surfaced. */
export const INSPECTION_RULES = [
  'schema-empty',
  'schema-relation-dangling',
  'draft-edge-dangling',
  'graph-unreviewed',
  'annotations-active',
] as const;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function asString(value: unknown, fallback = ''): string {
  return typeof value === 'string' ? value.trim() : fallback;
}

function asCount(value: unknown): number {
  return typeof value === 'number' && Number.isFinite(value) && value > 0
    ? Math.floor(value)
    : 0;
}

function asSeverity(value: unknown): BlueprintIssue['severity'] | null {
  const text = asString(value).toLowerCase();
  return SEVERITIES.includes(text as BlueprintIssue['severity'])
    ? (text as BlueprintIssue['severity'])
    : null;
}

/** Validates one issue; malformed entries or unknown check families are dropped. */
export function normalizeBlueprintIssue(value: unknown): BlueprintIssue | null {
  if (!isRecord(value)) return null;
  const id = asString(value.id);
  const rule = asString(value.rule);
  const severity = asSeverity(value.severity);
  const title = asString(value.title);
  const detail = asString(value.detail);
  const targetKind = asString(value.targetKind);
  const targetId = asString(value.targetId);
  if (
    !id ||
    !rule ||
    !severity ||
    !title ||
    !detail ||
    !targetKind ||
    !targetId ||
    !(INSPECTION_RULES as readonly string[]).includes(rule)
  ) {
    return null;
  }
  const targetName = asString(value.targetName);
  const anchor = normalizeAnnotationAnchor(value.anchor);
  const patch: BlueprintPatch | undefined = normalizeBlueprintPatch(value.patch);
  const autoFixable = value.autoFixable === true && Boolean(patch);
  return {
    id,
    rule,
    severity,
    title,
    detail,
    targetKind,
    targetId,
    ...(targetName ? { targetName } : {}),
    ...(anchor ? { anchor } : {}),
    autoFixable,
    ...(patch ? { patch } : {}),
  };
}

/** Validates POST /api/scopes/{id}/blueprint/inspect without trusting the body. */
export function normalizeBlueprintInspection(value: unknown): BlueprintInspection {
  const raw = isRecord(value) ? value : {};
  const issues: BlueprintIssue[] = [];
  const seen = new Set<string>();
  for (const entry of Array.isArray(raw.issues) ? raw.issues : []) {
    const issue = normalizeBlueprintIssue(entry);
    if (!issue || seen.has(issue.id)) continue;
    seen.add(issue.id);
    issues.push(issue);
  }
  const checked = isRecord(raw.checked) ? raw.checked : {};
  return {
    issues,
    checked: {
      schemas: asCount(checked.schemas),
      drafts: asCount(checked.drafts),
      edges: asCount(checked.edges),
      rules: asCount(checked.rules),
    },
    unreviewedChanges: asCount(raw.unreviewedChanges),
    activeAnnotations: asCount(raw.activeAnnotations),
  };
}

/** Validates the fix route body; applied/skipped keep only non-empty ids. */
export function normalizeBlueprintInspectFix(value: unknown): BlueprintInspectFixResult {
  const raw = isRecord(value) ? value : {};
  const ids = (input: unknown): string[] =>
    (Array.isArray(input) ? input : [])
      .map((entry) => asString(entry))
      .filter((entry) => entry.length > 0);
  return {
    inspection: normalizeBlueprintInspection(raw.inspection),
    applied: ids(raw.applied),
    skipped: ids(raw.skipped),
  };
}

/** Validates the annotation route body; annotations reuse the shared normalizer. */
export function normalizeBlueprintInspectAnnotate(
  value: unknown
): BlueprintInspectAnnotateResult {
  const raw = isRecord(value) ? value : {};
  const annotations: Annotation[] = (Array.isArray(raw.annotations) ? raw.annotations : [])
    .map(normalizeAnnotation)
    .filter((entry): entry is Annotation => Boolean(entry));
  const skipped = (Array.isArray(raw.skipped) ? raw.skipped : [])
    .map((entry) => asString(entry))
    .filter((entry) => entry.length > 0);
  return {
    inspection: normalizeBlueprintInspection(raw.inspection),
    annotations,
    skipped,
  };
}

/** Issue counts used by the summary chip, tabs and footer selections. */
export function inspectionCounts(issues: readonly BlueprintIssue[]): {
  total: number;
  errors: number;
  warnings: number;
  info: number;
  autoFixable: number;
  needReview: number;
  autoFixableIds: string[];
} {
  let errors = 0;
  let warnings = 0;
  let info = 0;
  const autoFixableIds: string[] = [];
  for (const issue of issues) {
    if (issue.severity === 'error') errors += 1;
    else if (issue.severity === 'warning') warnings += 1;
    else info += 1;
    if (isAutoFixableIssue(issue)) autoFixableIds.push(issue.id);
  }
  return {
    total: issues.length,
    errors,
    warnings,
    info,
    autoFixable: autoFixableIds.length,
    needReview: issues.length - autoFixableIds.length,
    autoFixableIds,
  };
}

/** True only when the issue carries both the flag and its complete patch. */
export function isAutoFixableIssue(issue: BlueprintIssue): boolean {
  return issue.autoFixable === true && Boolean(issue.patch);
}

/** Splits auto-fixable and review work so the modal can give each its section. */
export function partitionInspectionIssues(issues: readonly BlueprintIssue[]): {
  autoFixable: BlueprintIssue[];
  needReview: BlueprintIssue[];
} {
  const autoFixable: BlueprintIssue[] = [];
  const needReview: BlueprintIssue[] = [];
  for (const issue of issues) {
    if (isAutoFixableIssue(issue)) autoFixable.push(issue);
    else needReview.push(issue);
  }
  return { autoFixable, needReview };
}

/** Applies the severity filter tab; `all` keeps the server order. */
export function filterInspectionIssues(
  issues: readonly BlueprintIssue[],
  filter: InspectionFilter
): BlueprintIssue[] {
  if (filter === 'all') return [...issues];
  return issues.filter((issue) => issue.severity === filter);
}

/** Target suffix shown after the issue title. */
export function issueTargetLabel(issue: BlueprintIssue): string {
  if (issue.targetKind === 'project') return issue.targetName || 'Project';
  if (issue.targetName && issue.targetName !== issue.targetId) {
    return `${issue.targetName} (${issue.targetId})`;
  }
  return issue.targetName || issue.targetId;
}

/** Issue ids that can be opened as annotations for the selected filter tab. */
export function annotationCandidateIds(
  issues: readonly BlueprintIssue[],
  filter: InspectionFilter
): string[] {
  return filterInspectionIssues(issues, filter).map((issue) => issue.id);
}
