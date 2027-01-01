/** HTTP helpers for strategy lists, `.agents/strategy.yaml` and archived skills. */
import type { ScopeDescriptor } from '../types/index';
import { normalizeGoalState, type GoalState } from './goals';
import {
  normalizeArchivedSkills,
  normalizeStrategies,
  normalizeStrategyManifestStatus,
  type ArchivedSkill,
  type StrategyListResult,
  type StrategyManifest,
  type StrategyManifestStatus,
  type StrategySaveResult,
  type StrategyDetachResult,
  type StrategyStatusResult,
} from './strategies';

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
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
      // fall back to raw body
    }
  }
  return `request failed (${response.status})`;
}

function normalizeStatusEnvelope(raw: unknown): StrategyStatusResult {
  const record = isRecord(raw) ? raw : {};
  const state = isRecord(record.state) ? normalizeGoalState(record.state) : undefined;
  return {
    manifest: normalizeStrategyManifestStatus(record.manifest),
    ...(state ? { state } : {}),
    archivedSkills: normalizeArchivedSkills(record.archivedSkills),
  };
}

/** Reads built-in, project manifest and legacy strategies for the project. */
export async function fetchStrategies(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<StrategyListResult> {
  const response = await fetch(`/api/strategies?scopeId=${encodeURIComponent(scope.id)}`, {
    signal,
  });
  if (!response.ok) throw new Error(await requestError(response));
  return normalizeStrategies(await response.json());
}

/** Selects the project's active implementation strategy. */
export async function selectStrategy(
  scope: ScopeDescriptor,
  strategyId: string,
  signal?: AbortSignal
): Promise<void> {
  const response = await fetch(`/api/scopes/${encodeURIComponent(scope.id)}/goal-state`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ activeStrategyId: strategyId }),
    signal,
  });
  if (!response.ok) throw new Error(await requestError(response));
}

/** Selects the project's active planning skill (accepts id or folder slug). */
export async function selectActiveSkill(
  scope: ScopeDescriptor,
  skillId: string,
  signal?: AbortSignal
): Promise<void> {
  const response = await fetch(`/api/scopes/${encodeURIComponent(scope.id)}/goal-state`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ activeSkillId: skillId }),
    signal,
  });
  if (!response.ok) throw new Error(await requestError(response));
}

/** Reads `.agents/strategy.yaml` status for one project. */
export async function fetchStrategyStatus(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<StrategyStatusResult> {
  const response = await fetch(`/api/scopes/${encodeURIComponent(scope.id)}/strategy`, {
    signal,
  });
  if (!response.ok) throw new Error(await requestError(response));
  return normalizeStatusEnvelope(await response.json());
}

function manifestRequestInit(input: StrategyManifest | string): RequestInit {
  if (typeof input === 'string') {
    return {
      headers: { 'Content-Type': 'text/yaml' },
      body: input,
    };
  }
  return {
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(input),
  };
}

/** Saves/replaces `.agents/strategy.yaml`; server validates strictly. */
export async function saveStrategyManifest(
  scope: ScopeDescriptor,
  input: StrategyManifest | string
): Promise<StrategySaveResult> {
  const response = await fetch(`/api/scopes/${encodeURIComponent(scope.id)}/strategy`, {
    method: 'PUT',
    ...manifestRequestInit(input),
  });
  if (!response.ok) throw new Error(await requestError(response));
  const raw = (await response.json()) as unknown;
  const record = isRecord(raw) ? raw : {};
  return { ...normalizeStatusEnvelope(raw), replaced: record.replaced === true };
}

/** Validates candidate manifest text/object without writing it. */
export async function validateStrategyManifest(
  scope: ScopeDescriptor,
  input: StrategyManifest | string
): Promise<StrategyManifestStatus> {
  const response = await fetch(
    `/api/scopes/${encodeURIComponent(scope.id)}/strategy/validate`,
    { method: 'POST', ...manifestRequestInit(input) }
  );
  if (!response.ok) throw new Error(await requestError(response));
  const raw = (await response.json()) as unknown;
  return normalizeStrategyManifestStatus(isRecord(raw) ? raw.manifest : null);
}

/** Removes `.agents/strategy.yaml` and falls back to the built-in default. */
export async function detachStrategy(scope: ScopeDescriptor): Promise<StrategyDetachResult> {
  const response = await fetch(`/api/scopes/${encodeURIComponent(scope.id)}/strategy`, {
    method: 'DELETE',
  });
  if (!response.ok) throw new Error(await requestError(response));
  const raw = (await response.json()) as unknown;
  const record = isRecord(raw) ? raw : {};
  return { ...normalizeStatusEnvelope(raw), detached: record.detached === true };
}

/** Lists archived custom skills without reactivating them. */
export async function fetchArchivedSkills(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<ArchivedSkill[]> {
  const response = await fetch(
    `/api/scopes/${encodeURIComponent(scope.id)}/skills/archived`,
    { signal }
  );
  if (!response.ok) throw new Error(await requestError(response));
  const raw = (await response.json()) as unknown;
  return normalizeArchivedSkills(isRecord(raw) ? raw.archivedSkills : null);
}

/** Explicitly deletes one archived custom skill (builtins stay protected). */
export async function deleteArchivedSkill(scope: ScopeDescriptor, skillId: string): Promise<void> {
  const response = await fetch(
    `/api/scopes/${encodeURIComponent(scope.id)}/skills/${encodeURIComponent(skillId)}`,
    { method: 'DELETE' }
  );
  if (!response.ok) throw new Error(await requestError(response));
}

export type { GoalState };
