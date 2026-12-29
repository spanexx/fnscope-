/**
 * Execution strategy plugin shapes and HTTP helpers. Kept separate from
 * `goals.ts` so the pure goal/plan normalizers stay runtime-free for tests.
 */
import type { ScopeDescriptor } from '../types/index';
import type { ExecutionStrategy, StrategyListResult } from './goals';

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function text(value: unknown, fallback = ''): string {
  return typeof value === 'string' ? value : fallback;
}

/** Tolerant normalizer for one execution strategy plugin. */
export function normalizeStrategy(value: unknown): ExecutionStrategy | null {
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
    kind: text(value.kind, 'pipeline') || 'pipeline',
    watcherMode: text(value.watcherMode, 'nudge') || 'nudge',
    workflow: Array.isArray(value.workflow)
      ? value.workflow.filter((item): item is string => typeof item === 'string' && item.length > 0)
      : [],
    builtin: value.builtin === true,
  };
}

/** Normalizer for `GET /api/strategies?scopeId=...`. */
export function normalizeStrategies(raw: unknown): StrategyListResult {
  const record = isRecord(raw) ? raw : {};
  const strategies = Array.isArray(record.strategies)
    ? record.strategies
        .map(normalizeStrategy)
        .filter((item): item is ExecutionStrategy => Boolean(item))
    : [];
  return {
    strategies,
    activeStrategyId: text(record.activeStrategyId, 'feature-pipeline') || 'feature-pipeline',
  };
}

/** Reads built-in plus custom strategies for the project. */
export async function fetchStrategies(
  scope: ScopeDescriptor,
  signal?: AbortSignal
): Promise<StrategyListResult> {
  const response = await fetch(
    `/api/strategies?scopeId=${encodeURIComponent(scope.id)}`,
    { signal }
  );
  if (!response.ok) {
    throw new Error(`strategy request failed (${response.status})`);
  }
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
  if (!response.ok) {
    throw new Error(`strategy select failed (${response.status})`);
  }
}
