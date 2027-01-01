/**
 * Execution strategy, `.agents/strategy.yaml` manifest and archived-skill
 * shapes, tolerant normalizers and HTTP helpers. Kept out of `goals.ts` so
 * the goal/plan pure module stays within its size cap.
 */
import {
  normalizeSkill,
  type ExecutionStrategy,
  type GoalState,
  type SkillRecord,
} from './goals';

export interface StrategyRoute {
  skill: string;
  required_docs: string[];
  sync_docs: boolean;
}

export interface StrategyRoutes {
  new_feature: StrategyRoute;
  bug_or_gap: StrategyRoute;
}

export interface StrategyManifest {
  schemaVersion: number;
  id: string;
  name: string;
  description: string;
  routes: StrategyRoutes;
  supporting_skills: string[];
}

export interface StrategySkillBinding {
  slug: string;
  skillId: string;
  name: string;
  source: string;
  available: boolean;
}

export interface StrategyManifestStatus {
  source: string;
  present: boolean;
  path?: string;
  valid: boolean;
  error?: string;
  manifest?: StrategyManifest;
  resolvedSkills: StrategySkillBinding[];
  missingSkills: string[];
}

export interface StrategyRecord extends ExecutionStrategy {
  routes: StrategyRoutes;
  supportingSkills: string[];
  source: string;
}

export interface ArchivedSkill extends SkillRecord {
  archived: boolean;
}

export interface StrategyListResult {
  strategies: StrategyRecord[];
  activeStrategyId: string;
  manifest: StrategyManifestStatus;
  archivedSkills: ArchivedSkill[];
}

export interface StrategyStatusResult {
  manifest: StrategyManifestStatus;
  state?: GoalState;
  archivedSkills: ArchivedSkill[];
}

export interface StrategySaveResult extends StrategyStatusResult {
  replaced: boolean;
}

export interface StrategyDetachResult extends StrategyStatusResult {
  detached: boolean;
}

export const STRATEGY_REQUIRED_DOCS = ['GRILL', 'PRD-TRD', 'IMPL'] as const;
export const STRATEGY_FILE_PATH = '.agents/strategy.yaml';
/** Project-safe starter id; the built-in default manifest id is reserved. */
export const STARTER_STRATEGY_ID = 'project-strategy';

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function text(value: unknown, fallback = ''): string {
  return typeof value === 'string' ? value : fallback;
}

function list(value: unknown): string[] {
  if (!Array.isArray(value)) return [];
  return value.filter((item): item is string => typeof item === 'string');
}

function emptyRoute(): StrategyRoute {
  return { skill: '', required_docs: [], sync_docs: false };
}

function normalizeStrategyRoute(value: unknown): StrategyRoute {
  if (!isRecord(value)) return emptyRoute();
  return {
    skill: text(value.skill).trim(),
    required_docs: list(value.required_docs ?? value.requiredDocs),
    sync_docs: value.sync_docs === true || value.syncDocs === true,
  };
}

export function normalizeStrategyRoutes(value: unknown): StrategyRoutes {
  const record = isRecord(value) ? value : {};
  return {
    new_feature: normalizeStrategyRoute(record.new_feature ?? record.newFeature),
    bug_or_gap: normalizeStrategyRoute(record.bug_or_gap ?? record.bugOrGap),
  };
}

export function normalizeStrategyManifest(value: unknown): StrategyManifest | null {
  if (!isRecord(value)) return null;
  const id = text(value.id).trim();
  const name = text(value.name).trim();
  if (!id || !name) return null;
  const version =
    typeof value.schemaVersion === 'number' && Number.isFinite(value.schemaVersion)
      ? value.schemaVersion
      : 1;
  return {
    schemaVersion: version,
    id,
    name,
    description: text(value.description),
    routes: normalizeStrategyRoutes(value.routes),
    supporting_skills: list(value.supporting_skills ?? value.supportingSkills),
  };
}

function normalizeBinding(value: unknown): StrategySkillBinding | null {
  if (!isRecord(value)) return null;
  const slug = text(value.slug).trim();
  if (!slug) return null;
  return {
    slug,
    skillId: text(value.skillId),
    name: text(value.name),
    source: text(value.source, 'missing'),
    available: value.available === true,
  };
}

export function emptyManifestStatus(): StrategyManifestStatus {
  return {
    source: 'default',
    present: false,
    valid: true,
    resolvedSkills: [],
    missingSkills: [],
  };
}

export function normalizeStrategyManifestStatus(value: unknown): StrategyManifestStatus {
  if (!isRecord(value)) return emptyManifestStatus();
  const manifest = normalizeStrategyManifest(value.manifest);
  const error = text(value.error).trim();
  return {
    source: text(value.source, 'default') || 'default',
    present: value.present === true,
    ...(text(value.path) ? { path: text(value.path) } : {}),
    valid: value.valid !== false,
    ...(error ? { error } : {}),
    ...(manifest ? { manifest } : {}),
    resolvedSkills: Array.isArray(value.resolvedSkills)
      ? value.resolvedSkills
          .map(normalizeBinding)
          .filter((item): item is StrategySkillBinding => Boolean(item))
      : [],
    missingSkills: list(value.missingSkills),
  };
}

export function normalizeStrategy(value: unknown): StrategyRecord | null {
  if (!isRecord(value)) return null;
  const id = text(value.id).trim();
  const name = text(value.name).trim();
  const instructions = text(value.instructions);
  if (!id || !name || !instructions.trim()) return null;
  const routes = normalizeStrategyRoutes(value.routes);
  const hasRoutes = Boolean(routes.new_feature.skill || routes.bug_or_gap.skill);
  return {
    id,
    name,
    description: text(value.description),
    instructions,
    kind: text(value.kind, 'pipeline') || 'pipeline',
    watcherMode: text(value.watcherMode, 'nudge') || 'nudge',
    workflow: list(value.workflow),
    builtin: value.builtin === true,
    routes,
    supportingSkills: list(value.supportingSkills ?? value.supporting_skills),
    source:
      text(value.source) ||
      (value.builtin === true ? 'builtin' : hasRoutes ? 'legacy' : 'legacy'),
  };
}

function normalizeArchivedSkill(value: unknown): ArchivedSkill | null {
  const skill = normalizeSkill(value);
  if (!skill) return null;
  return { ...skill, archived: isRecord(value) && value.archived === true };
}

export function normalizeArchivedSkills(value: unknown): ArchivedSkill[] {
  return Array.isArray(value)
    ? value
        .map(normalizeArchivedSkill)
        .filter((item): item is ArchivedSkill => Boolean(item))
    : [];
}

/** Normalizer for `GET /api/strategies?scopeId=...` and related strategy routes. */
export function normalizeStrategies(raw: unknown): StrategyListResult {
  const record = isRecord(raw) ? raw : {};
  const strategies = Array.isArray(record.strategies)
    ? record.strategies
        .map(normalizeStrategy)
        .filter((item): item is StrategyRecord => Boolean(item))
    : [];
  return {
    strategies,
    activeStrategyId: text(record.activeStrategyId, 'feature-pipeline') || 'feature-pipeline',
    manifest: normalizeStrategyManifestStatus(record.manifest),
    archivedSkills: normalizeArchivedSkills(record.archivedSkills),
  };
}

/**
 * Seeds a valid project manifest from the built-in default routes.
 * The built-in default id is reserved by server validation, so the starter uses
 * a project-safe id while keeping the default routes, docs and supporting skills.
 */
export function starterStrategyManifest(base?: StrategyManifest | null): StrategyManifest {
  const fallback: StrategyRoutes = {
    new_feature: {
      skill: 'feature-pipeline',
      required_docs: [...STRATEGY_REQUIRED_DOCS],
      sync_docs: false,
    },
    bug_or_gap: { skill: 'surgical-change', required_docs: [], sync_docs: true },
  };
  const routes = base?.routes ?? fallback;
  return {
    schemaVersion: 1,
    id: STARTER_STRATEGY_ID,
    name: 'Project Strategy',
    description:
      base?.description?.trim() ||
      'Default workflow using GRILL, PRD-TRD/IMPL, and doc-synced surgical edits.',
    routes: {
      new_feature: {
        skill: routes.new_feature.skill,
        required_docs: [...routes.new_feature.required_docs],
        sync_docs: routes.new_feature.sync_docs,
      },
      bug_or_gap: {
        skill: routes.bug_or_gap.skill,
        required_docs: [...routes.bug_or_gap.required_docs],
        sync_docs: routes.bug_or_gap.sync_docs,
      },
    },
    supporting_skills: base?.supporting_skills?.length
      ? [...base.supporting_skills]
      : ['feature-pipeline', 'surgical-change'],
  };
}

/** Route definitions shown for the active strategy (falls back to the manifest). */
export function activeStrategyRoutes(list: StrategyListResult): StrategyRoutes {
  const active = list.strategies.find((item) => item.id === list.activeStrategyId);
  const hasStrategyRoutes =
    active &&
    (active.routes.new_feature.skill !== '' || active.routes.bug_or_gap.skill !== '');
  if (hasStrategyRoutes) return active.routes;
  if (list.manifest.manifest?.routes) return list.manifest.manifest.routes;
  return {
    new_feature: {
      skill: 'feature-pipeline',
      required_docs: ['GRILL', 'PRD-TRD', 'IMPL'],
      sync_docs: false,
    },
    bug_or_gap: { skill: 'surgical-change', required_docs: [], sync_docs: true },
  };
}

/** Resolves `new_feature` route skill slug and concrete skill id for goal-state. */
export function newFeatureRouteSkill(list: StrategyListResult): { slug: string; skillId: string } {
  const slug = activeStrategyRoutes(list).new_feature.skill.trim() || 'feature-pipeline';
  const binding = list.manifest.resolvedSkills.find((item) => item.slug === slug);
  return {
    slug,
    skillId: binding && binding.available && binding.skillId ? binding.skillId : slug,
  };
}
