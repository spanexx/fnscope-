/**
 * Typed view of the path-safe generation plan. The server owns the write rules;
 * this module only refuses to believe a malformed payload and derives summary
 * counts so the dialog and the generated chips stay consistent.
 */

/** One planned file action; only created/updated are ever written. */
export type GenerateAction = 'created' | 'updated' | 'unchanged' | 'blocked';

const ACTIONS: readonly GenerateAction[] = ['created', 'updated', 'unchanged', 'blocked'];

/** One project-relative file in a generation plan. */
export interface GeneratedFile {
  path: string;
  action: GenerateAction;
  bytes: number;
  diff: string;
  /** Target already carries the fnscope marker, so overwriting it is owned. */
  generated: boolean;
}

/** Maps one draft function to the generated file and symbol it became. */
export interface GeneratedLink {
  fnId: string;
  file: string;
  symbol: string;
}

/** The dry-run plan or the applied result returned by `POST /generate`. */
export interface GeneratePlan {
  files: GeneratedFile[];
  links: GeneratedLink[];
  language: string;
  framework?: string;
  database?: string;
  created: number;
  updated: number;
  unchanged: number;
  blocked: number;
  applied: boolean;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function asString(value: unknown, fallback = ''): string {
  return typeof value === 'string' ? value : fallback;
}

function actionOf(value: unknown): GenerateAction | null {
  return typeof value === 'string' && (ACTIONS as readonly string[]).includes(value)
    ? (value as GenerateAction)
    : null;
}

function bytesOf(value: unknown): number {
  return typeof value === 'number' && Number.isFinite(value) && value >= 0
    ? Math.round(value)
    : 0;
}

function optionalText(value: unknown): string | undefined {
  const text = asString(value).trim();
  return text ? text : undefined;
}

function normalizeFile(value: unknown): GeneratedFile | null {
  if (!isRecord(value)) return null;
  const path = asString(value.path).trim();
  const action = actionOf(value.action);
  if (!path || !action) return null;
  return {
    path,
    action,
    bytes: bytesOf(value.bytes),
    diff: asString(value.diff),
    generated: value.generated === true,
  };
}

function normalizeLink(value: unknown): GeneratedLink | null {
  if (!isRecord(value)) return null;
  const fnId = asString(value.fnId).trim();
  const file = asString(value.file).trim();
  const symbol = asString(value.symbol).trim();
  if (!fnId || !file || !symbol) return null;
  return { fnId, file, symbol };
}

/** Normalizes the HTTP body; junk entries are dropped and counts are never trusted. */
export function normalizeGeneratePlan(value: unknown): GeneratePlan {
  const source = isRecord(value) ? value : {};
  const files: GeneratedFile[] = [];
  for (const entry of Array.isArray(source.files) ? source.files : []) {
    const file = normalizeFile(entry);
    if (file) files.push(file);
  }

  const links: GeneratedLink[] = [];
  for (const entry of Array.isArray(source.links) ? source.links : []) {
    const link = normalizeLink(entry);
    if (link) links.push(link);
  }

  const plan: GeneratePlan = {
    files,
    links,
    language: optionalText(source.language) ?? 'typescript',
    created: 0,
    updated: 0,
    unchanged: 0,
    blocked: 0,
    applied: source.applied === true,
  };
  const framework = optionalText(source.framework);
  if (framework) plan.framework = framework;
  const database = optionalText(source.database);
  if (database) plan.database = database;

  for (const file of files) plan[file.action] += 1;
  return plan;
}

/** Counts the dialog shows; links count drafts that gained a generated file. */
export function planSummary(plan: GeneratePlan): {
  created: number;
  updated: number;
  unchanged: number;
  blocked: number;
  links: number;
} {
  return {
    created: plan.created,
    updated: plan.updated,
    unchanged: plan.unchanged,
    blocked: plan.blocked,
    links: Array.isArray(plan.links) ? plan.links.length : 0,
  };
}

/** Draft ids that a real apply linked to a generated file; empty before an apply. */
export function generatedFnIds(plan: GeneratePlan): Set<string> {
  const ids = new Set<string>();
  for (const link of Array.isArray(plan.links) ? plan.links : []) {
    if (link && typeof link.fnId === 'string' && link.fnId) ids.add(link.fnId);
  }
  return ids;
}

/** True when any target is protected; the dialog must warn before Confirm. */
export function isBlocked(plan: GeneratePlan): boolean {
  return plan.blocked > 0;
}
