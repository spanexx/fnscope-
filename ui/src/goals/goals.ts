/**
 * Goal, skill and per-patch plan shapes plus tolerant normalizers. Pure
 * helpers live here so the UI tests can bundle them without React.
 */

export type PlanPatchStatus = 'planned' | 'in_progress' | 'done';
export type GoalRevisionStatus = 'approved' | 'proposed' | 'rejected';

export interface GoalRecord {
  id: string;
  title: string;
  intent: string;
  constraints: string[];
  revision: number;
  createdAt: string;
  updatedAt: string;
}

export interface GoalRevision {
  id: string;
  goalId: string;
  revision: number;
  title: string;
  intent: string;
  constraints: string[];
  status: GoalRevisionStatus | string;
  author: string;
  note: string;
  createdAt: string;
}

export interface SkillRecord {
  id: string;
  name: string;
  description: string;
  instructions: string;
  builtin: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface GoalState {
  activeGoalId: string | null;
  activeSkillId: string;
  activeStrategyId: string;
}

export interface GoalArea {
  id: string;
  title: string;
  quote: string;
}

export interface GoalRef {
  quote: string;
  areaId?: string;
}

export interface ExecutionStrategy {
  id: string;
  name: string;
  description: string;
  instructions: string;
  kind: string;
  watcherMode: string;
  workflow: string[];
  builtin: boolean;
}

export interface StrategyListResult {
  strategies: ExecutionStrategy[];
  activeStrategyId: string;
}

export interface PlanPatch {
  id: string;
  title: string;
  summary: string;
  status: PlanPatchStatus | string;
  schemaIds: string[];
  draftIds: string[];
  dependsOn: string[];
  goalRefs: GoalRef[];
}

export interface PlanRecord {
  id: string;
  goalId: string;
  goalRevision: number;
  skillId: string;
  title: string;
  summary: string;
  patches: PlanPatch[];
  createdAt: string;
  updatedAt: string;
}

export interface GoalListResult {
  goals: GoalRecord[];
  state: GoalState;
}

export interface SkillListResult {
  skills: SkillRecord[];
  activeSkillId: string;
}

export interface GoalDetailResult {
  goal: GoalRecord | null;
  areas: GoalArea[];
  revisions: GoalRevision[];
  plans: PlanRecord[];
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function text(value: unknown, fallback = ''): string {
  return typeof value === 'string' ? value : fallback;
}

function list(value: unknown): string[] {
  if (!Array.isArray(value)) return [];
  return value.filter((item): item is string => typeof item === 'string' && item.length > 0);
}

function count(value: unknown, fallback = 0): number {
  return typeof value === 'number' && Number.isFinite(value) ? value : fallback;
}

/** Parses the same goal import text the server accepts: JSON or plain text. */
export function parseGoalText(input: string): {
  title: string;
  intent: string;
  constraints: string[];
} {
  const trimmed = input.trim();
  if (trimmed.startsWith('{')) {
    try {
      const parsed: unknown = JSON.parse(trimmed);
      if (isRecord(parsed)) {
        let title = text(parsed.title).trim();
        let intent = text(parsed.intent).trim();
        const constraints = list(parsed.constraints);
        if (title || intent) {
          if (!title) title = intent.split(/\r?\n/)[0]?.trim() || 'Goal';
          if (!intent) intent = title;
          return { title, intent, constraints };
        }
      }
    } catch {
      // fall through to plain-text parsing
    }
  }
  const lines = trimmed
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean);
  const title = (lines.shift() || '').replace(/^#+\s*/, '').trim();
  const intent = lines.length ? lines.join('\n') : title;
  return { title, intent, constraints: [] };
}

/** Parses skill import text: JSON (`name`, `description`, `instructions`) or plain. */
export function parseSkillText(input: string): {
  name: string;
  description: string;
  instructions: string;
} {
  const trimmed = input.trim();
  if (trimmed.startsWith('{')) {
    try {
      const parsed: unknown = JSON.parse(trimmed);
      if (isRecord(parsed)) {
        const name = text(parsed.name).trim();
        const description = text(parsed.description).trim();
        const instructions = text(parsed.instructions).trim();
        if (name && instructions) return { name, description, instructions };
      }
    } catch {
      // fall through to plain-text parsing
    }
  }
  const lines = trimmed
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean);
  const name = lines.shift() || '';
  const rest = lines.join('\n');
  return { name, description: '', instructions: rest || name };
}

export function normalizeGoalRecord(value: unknown): GoalRecord | null {
  if (!isRecord(value)) return null;
  const id = text(value.id).trim();
  const title = text(value.title).trim();
  const intent = text(value.intent).trim();
  if (!id || !title || !intent) return null;
  return {
    id,
    title,
    intent,
    constraints: list(value.constraints),
    revision: count(value.revision, 1),
    createdAt: text(value.createdAt),
    updatedAt: text(value.updatedAt),
  };
}

export function normalizeGoalRevision(value: unknown): GoalRevision | null {
  if (!isRecord(value)) return null;
  const id = text(value.id).trim();
  const revision = count(value.revision);
  if (!id || revision <= 0) return null;
  return {
    id,
    goalId: text(value.goalId),
    revision,
    title: text(value.title),
    intent: text(value.intent),
    constraints: list(value.constraints),
    status: text(value.status, 'proposed'),
    author: text(value.author, 'agent'),
    note: text(value.note),
    createdAt: text(value.createdAt),
  };
}

export function normalizeSkill(value: unknown): SkillRecord | null {
  if (!isRecord(value)) return null;
  const id = text(value.id).trim();
  const name = text(value.name).trim();
  const instructions = text(value.instructions);
  if (!id || !name || !instructions.trim()) return null;
  return {
    id,
    name,
    description: text(value.description),
    instructions,
    builtin: value.builtin === true || id === 'builtin-default',
    createdAt: text(value.createdAt),
    updatedAt: text(value.updatedAt),
  };
}

export function normalizeGoalState(value: unknown): GoalState {
  const raw = isRecord(value) ? value : {};
  const activeGoal = raw.activeGoalId;
  return {
    activeGoalId: typeof activeGoal === 'string' && activeGoal ? activeGoal : null,
    activeSkillId: text(raw.activeSkillId, 'builtin-default') || 'builtin-default',
    activeStrategyId: text(raw.activeStrategyId, 'feature-pipeline') || 'feature-pipeline',
  };
}

/** Tolerant normalizer for one deterministic goal area. */
export function normalizeGoalArea(value: unknown): GoalArea | null {
  if (!isRecord(value)) return null;
  const id = text(value.id).trim();
  const quote = text(value.quote).trim();
  if (!id || !quote) return null;
  return { id, title: text(value.title, quote), quote };
}

/** Accepts a goalRef string or `{quote, areaId?}` object. */
export function normalizeGoalRef(value: unknown): GoalRef | null {
  if (typeof value === 'string') {
    const quote = value.trim();
    return quote ? { quote } : null;
  }
  if (!isRecord(value)) return null;
  const quote = text(value.quote).trim();
  if (!quote) return null;
  const areaId = text(value.areaId).trim();
  return areaId ? { quote, areaId } : { quote };
}

export function normalizePlanPatch(value: unknown): PlanPatch | null {
  if (!isRecord(value)) return null;
  const title = text(value.title).trim();
  if (!title) return null;
  const status = text(value.status, 'planned');
  return {
    id: text(value.id),
    title,
    summary: text(value.summary),
    status: ['planned', 'in_progress', 'done'].includes(status) ? status : 'planned',
    schemaIds: list(value.schemaIds),
    draftIds: list(value.draftIds),
    dependsOn: list(value.dependsOn),
    goalRefs: Array.isArray(value.goalRefs)
      ? value.goalRefs.map(normalizeGoalRef).filter((item): item is GoalRef => Boolean(item))
      : [],
  };
}

export function normalizePlanRecord(value: unknown): PlanRecord | null {
  if (!isRecord(value)) return null;
  const id = text(value.id).trim();
  const title = text(value.title).trim();
  if (!id || !title) return null;
  const patches = Array.isArray(value.patches)
    ? value.patches.map(normalizePlanPatch).filter((patch): patch is PlanPatch => Boolean(patch))
    : [];
  return {
    id,
    goalId: text(value.goalId),
    goalRevision: count(value.goalRevision),
    skillId: text(value.skillId, 'builtin-default'),
    title,
    summary: text(value.summary),
    patches,
    createdAt: text(value.createdAt),
    updatedAt: text(value.updatedAt),
  };
}

export function normalizeGoalList(raw: unknown): GoalListResult {
  const record = isRecord(raw) ? raw : {};
  const goals = Array.isArray(record.goals)
    ? record.goals.map(normalizeGoalRecord).filter((goal): goal is GoalRecord => Boolean(goal))
    : [];
  return { goals, state: normalizeGoalState(record.state) };
}

export function normalizeGoalDetail(raw: unknown): GoalDetailResult {
  const record = isRecord(raw) ? raw : {};
  return {
    goal: normalizeGoalRecord(record.goal),
    areas: Array.isArray(record.areas)
      ? record.areas.map(normalizeGoalArea).filter((area): area is GoalArea => Boolean(area))
      : [],
    revisions: Array.isArray(record.revisions)
      ? record.revisions
          .map(normalizeGoalRevision)
          .filter((revision): revision is GoalRevision => Boolean(revision))
      : [],
    plans: Array.isArray(record.plans)
      ? record.plans.map(normalizePlanRecord).filter((plan): plan is PlanRecord => Boolean(plan))
      : [],
  };
}

export function normalizeSkillList(raw: unknown): SkillListResult {
  const record = isRecord(raw) ? raw : {};
  const skills = Array.isArray(record.skills)
    ? record.skills
        .map(normalizeSkill)
        .filter((skill): skill is SkillRecord => Boolean(skill))
    : [];
  return {
    skills,
    activeSkillId: text(record.activeSkillId, 'builtin-default') || 'builtin-default',
  };
}

export function normalizePlanList(raw: unknown): PlanRecord[] {
  const record = isRecord(raw) ? raw : {};
  return Array.isArray(record.plans)
    ? record.plans.map(normalizePlanRecord).filter((plan): plan is PlanRecord => Boolean(plan))
    : [];
}

/** Human label for a patch status. */
export function patchStatusLabel(status: string): string {
  if (status === 'in_progress') return 'in progress';
  if (status === 'done') return 'done';
  return 'planned';
}

/** Counts done and total patches for one plan. */
export function planProgress(plan: PlanRecord): { done: number; total: number } {
  return {
    done: plan.patches.filter((patch) => patch.status === 'done').length,
    total: plan.patches.length,
  };
}

/** Deterministic patch completion and quoted goal coverage for one plan. */
export function planCoverage(
  plan: PlanRecord,
  areas: GoalArea[],
  activeGoalRevision: number
): { covered: number; total: number; percent: number; stale: boolean } {
  const norm = (value: string) => value.trim().replace(/\s+/g, ' ').toLowerCase();
  const quotes = plan.patches.flatMap((patch) => patch.goalRefs.map((ref) => norm(ref.quote)));
  const covered = areas.filter((area) => {
    const target = norm(area.quote);
    return quotes.some((quote) => quote.length > 0 && target.includes(quote));
  }).length;
  const total = areas.length;
  return {
    covered,
    total,
    percent: total ? Math.floor((covered * 100) / total) : 0,
    stale: Boolean(activeGoalRevision) && plan.goalRevision !== activeGoalRevision,
  };
}

/** Display name for a skill id, falling back to the id itself. */
export function skillName(skills: SkillRecord[], skillId: string): string {
  return skills.find((skill) => skill.id === skillId)?.name ?? skillId;
}

/** Latest plan for a goal, or null. */
export function latestPlan(plans: PlanRecord[]): PlanRecord | null {
  if (!plans.length) return null;
  return [...plans].sort((a, b) =>
    (a.updatedAt || a.createdAt).localeCompare(b.updatedAt || b.createdAt)
  )[plans.length - 1];
}

/** Collapses Markdown goal text into one plain preview sentence. */
export function plainSummary(markdown: string, limit = 160): string {
  const text = markdown
    .replace(/```[\s\S]*?```/g, ' ')
    .replace(/`([^`]*)`/g, '$1')
    .replace(/!\[[^\]]*\]\([^)]*\)/g, ' ')
    .replace(/\[([^\]]+)\]\([^)]*\)/g, '$1')
    .replace(/^#{1,6}\s+/gm, '')
    .replace(/^\s*(?:[-*+]|\d+\.)\s+/gm, '')
    .replace(/[*_~>]+/g, '')
    .replace(/\s+/g, ' ')
    .trim();
  if (text.length <= limit) return text;
  return `${text.slice(0, Math.max(1, limit - 1))}…`;
}

/**
 * Drops a leading Markdown heading (or plain first line) that only repeats the
 * goal title, so a titled goal card never renders the title twice.
 */
export function goalMarkdownBody(markdown: string, title: string): string {
  const lines = markdown.replace(/\r\n/g, '\n').split('\n');
  let first = 0;
  while (first < lines.length && !lines[first].trim()) first += 1;
  if (first < lines.length) {
    const line = lines[first].trim();
    const heading = /^#{1,6}\s+(.+?)\s*#*$/.exec(line);
    const label = (heading ? heading[1] : line).replace(/[*_`~]/g, '').trim();
    if (label.toLowerCase() === title.trim().toLowerCase()) {
      return lines
        .slice(first + 1)
        .join('\n')
        .trim();
    }
  }
  return markdown.trim();
}
