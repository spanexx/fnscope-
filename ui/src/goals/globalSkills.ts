/** HTTP and pure helpers for user-global skills, promotion proposals and precedence. */
import type { ScopeDescriptor } from '../types/index';

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function text(value: unknown, fallback = ''): string {
  return typeof value === 'string' ? value : fallback;
}

function bool(value: unknown): boolean {
  return value === true;
}

export interface EffectiveSkillView {
  id: string;
  name: string;
  description: string;
  builtin: boolean;
  source: 'builtin' | 'global' | 'project' | string;
  shadows: string[];
  sourceProjectRoot?: string;
  sourceSkillId?: string;
}

export interface SkillConflictView {
  slug: string;
  winnerSource: string;
  winnerId: string;
  shadowedSource: string;
  shadowedId: string;
}

export interface SkillPromotionView {
  id: string;
  projectRoot: string;
  sourceSkillId: string;
  name: string;
  description: string;
  instructions: string;
  status: string;
  createdAt: string;
  resolvedAt?: string;
  resolvedGlobalSkillId?: string;
}

export interface EffectiveSkillsResult {
  skills: EffectiveSkillView[];
  conflicts: SkillConflictView[];
}

async function requestError(response: Response): Promise<string> {
  const body = await response.text().catch(() => '');
  if (body) {
    try {
      const parsed: unknown = JSON.parse(body);
      if (isRecord(parsed) && typeof parsed.error === 'string' && parsed.error.trim()) {
        return parsed.error;
      }
    } catch {
      // raw response text below
    }
  }
  return `request failed (${response.status})`;
}

/** Human label for a skill precedence source. */
export function skillSourceLabel(source: string): string {
  if (source === 'builtin') return 'Built-in';
  if (source === 'global') return 'Global';
  if (source === 'project') return 'Project';
  return source || 'Unknown';
}

export function normalizeEffectiveSkills(raw: unknown): EffectiveSkillsResult {
  const record = isRecord(raw) ? raw : {};
  const skills = Array.isArray(record.skills)
    ? record.skills.filter(isRecord).map((item) => ({
        id: text(item.id),
        name: text(item.name),
        description: text(item.description),
        builtin: bool(item.builtin),
        source: text(item.source, 'project'),
        shadows: Array.isArray(item.shadows)
          ? item.shadows.filter((value): value is string => typeof value === 'string')
          : [],
        ...(text(item.sourceProjectRoot) ? { sourceProjectRoot: text(item.sourceProjectRoot) } : {}),
        ...(text(item.sourceSkillId) ? { sourceSkillId: text(item.sourceSkillId) } : {}),
      }))
    : [];
  const conflicts = Array.isArray(record.conflicts)
    ? record.conflicts.filter(isRecord).map((item) => ({
        slug: text(item.slug),
        winnerSource: text(item.winnerSource),
        winnerId: text(item.winnerId),
        shadowedSource: text(item.shadowedSource),
        shadowedId: text(item.shadowedId),
      }))
    : [];
  return { skills, conflicts };
}

export function normalizeSkillPromotions(raw: unknown): SkillPromotionView[] {
  const record = isRecord(raw) ? raw : {};
  if (!Array.isArray(record.promotions)) return [];
  return record.promotions.filter(isRecord).map((item) => ({
    id: text(item.id),
    projectRoot: text(item.projectRoot),
    sourceSkillId: text(item.sourceSkillId),
    name: text(item.name),
    description: text(item.description),
    instructions: text(item.instructions),
    status: text(item.status, 'proposed'),
    createdAt: text(item.createdAt),
    ...(text(item.resolvedAt) ? { resolvedAt: text(item.resolvedAt) } : {}),
    ...(text(item.resolvedGlobalSkillId)
      ? { resolvedGlobalSkillId: text(item.resolvedGlobalSkillId) }
      : {}),
  }));
}

/** Fetches merged built-in, global and project skills with conflicts for one scope. */
export async function fetchEffectiveSkills(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<EffectiveSkillsResult> {
  const response = await fetch(`/api/scopes/${encodeURIComponent(scope.id)}/effective-skills`, {
    signal,
  });
  if (!response.ok) throw new Error(await requestError(response));
  return normalizeEffectiveSkills(await response.json());
}

/** Proposes promoting one project skill to the user-global store. */
export async function proposeGlobalPromotion(
  scope: ScopeDescriptor,
  skillId: string
): Promise<SkillPromotionView> {
  const response = await fetch(
    `/api/scopes/${encodeURIComponent(scope.id)}/skills/${encodeURIComponent(skillId)}/promote`,
    { method: 'POST' }
  );
  if (!response.ok) throw new Error(await requestError(response));
  const raw = await response.json();
  const normalized = normalizeSkillPromotions({ promotions: [raw] });
  if (!normalized[0]) throw new Error('promotion response was empty');
  return normalized[0];
}

/** Lists pending (proposed) promotion proposals. */
export async function fetchSkillPromotions(signal?: AbortSignal): Promise<SkillPromotionView[]> {
  const response = await fetch('/api/skill-promotions?status=proposed', { signal });
  if (!response.ok) throw new Error(await requestError(response));
  return normalizeSkillPromotions(await response.json());
}

/** Approves one promotion proposal and writes the global skill. */
export async function approveSkillPromotion(id: string): Promise<SkillPromotionView> {
  const response = await fetch(`/api/skill-promotions/${encodeURIComponent(id)}/approve`, {
    method: 'POST',
  });
  if (!response.ok) throw new Error(await requestError(response));
  const normalized = normalizeSkillPromotions({ promotions: [await response.json()] });
  if (!normalized[0]) throw new Error('promotion response was empty');
  return normalized[0];
}

/** Rejects one promotion proposal without changing the global store. */
export async function rejectSkillPromotion(id: string): Promise<SkillPromotionView> {
  const response = await fetch(`/api/skill-promotions/${encodeURIComponent(id)}/reject`, {
    method: 'POST',
  });
  if (!response.ok) throw new Error(await requestError(response));
  const normalized = normalizeSkillPromotions({ promotions: [await response.json()] });
  if (!normalized[0]) throw new Error('promotion response was empty');
  return normalized[0];
}
