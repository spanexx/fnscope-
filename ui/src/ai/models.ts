/**
 * Pure model-picker rules shared by the AI Settings modal and the composer.
 * Kept DOM-free so search, grouping, source filtering and recent history stay unit-tested.
 */
import { normalizeThinking, thinkingOptions } from '../assistant/session';
import type { AgentModelOption } from '../lib/types';

/** Where a model is served: fnscope's configured endpoint or OpenCode itself. */
export type ModelSource = 'provider' | 'opencode';

/** One provider (or Recent) section in the picker. */
export interface ModelGroup {
  id: string;
  label: string;
  models: AgentModelOption[];
}

/** A complete model + variant selection ready to persist. */
export interface ModelChoice {
  model: string;
  thinking: string;
  source: ModelSource;
}

/** LocalStorage key holding the most recently chosen model ids. */
export const RECENT_MODELS_KEY = 'fnscope.recentModels';
/** Maximum ids kept in the Recent group. */
export const RECENT_MODEL_LIMIT = 5;

/** Storage slice used by the recent list; injectable for tests. */
export type RecentStorage = Pick<Storage, 'getItem' | 'setItem'>;

/** True when `option` is served by OpenCode rather than the configured provider. */
export function modelSourceOf(option: AgentModelOption | null | undefined): ModelSource {
  return option?.source === 'opencode' ? 'opencode' : 'provider';
}

/** Engines other than OpenCode and Built-in own their own model selection. */
export function isExternalEngine(engineId: string | null | undefined): boolean {
  const id = (engineId ?? '').trim();
  return id !== '' && id !== 'auto' && id !== 'opencode' && id !== 'builtin';
}

/**
 * Models offered for one effective engine: OpenCode-native entries only when
 * OpenCode is active, provider entries always, nothing for external engines.
 */
export function sourceModelsFor(
  models: readonly AgentModelOption[],
  engineId: string | null | undefined
): AgentModelOption[] {
  if (isExternalEngine(engineId)) return [];
  if ((engineId ?? '').trim() === 'builtin') {
    return models.filter((option) => modelSourceOf(option) !== 'opencode');
  }
  return [...models];
}

/** Case-insensitive substring match on id, label and provider group. */
export function filterModels(
  models: readonly AgentModelOption[],
  query: string
): AgentModelOption[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return [...models];
  return models.filter((option) =>
    [option.id, option.label, option.provider ?? '']
      .join(' ')
      .toLowerCase()
      .includes(needle)
  );
}

/** Human group label for a model option. */
export function modelProviderLabel(option: AgentModelOption): string {
  const label = (option.provider ?? '').trim();
  if (label) return label;
  return modelSourceOf(option) === 'opencode' ? 'OpenCode' : 'Provider';
}

/**
 * Groups filtered models into a Recent section followed by provider sections,
 * keeping the server's provider order and dropping empty sections.
 */
export function groupModels(
  models: readonly AgentModelOption[],
  recentIds: readonly string[]
): ModelGroup[] {
  const groups: ModelGroup[] = [];
  const recent: AgentModelOption[] = [];
  for (const id of recentIds) {
    const match = models.find((option) => option.id === id);
    if (match && !recent.some((seen) => seen.id === match.id)) recent.push(match);
  }
  if (recent.length) {
    groups.push({ id: 'recent', label: 'Recent', models: recent });
  }
  const providerGroups = new Map<string, ModelGroup>();
  for (const option of models) {
    const label = modelProviderLabel(option);
    const id = `provider:${label}`;
    let group = providerGroups.get(id);
    if (!group) {
      group = { id, label, models: [] };
      providerGroups.set(id, group);
      groups.push(group);
    }
    group.models.push(option);
  }
  return groups;
}

/** Display label for a variant token; empty/default renders as `Default`. */
export function variantLabel(value: string | null | undefined): string {
  const token = (value ?? '').trim().toLowerCase();
  if (!token || token === 'default') return 'Default';
  return token.charAt(0).toUpperCase() + token.slice(1);
}

/** Builds the persisted choice for a row, keeping the variant only when advertised. */
export function selectionForModel(
  option: AgentModelOption,
  preferredThinking?: string | null
): ModelChoice {
  return {
    model: option.id,
    thinking: normalizeThinking(preferredThinking, thinkingOptions(option.thinking)),
    source: modelSourceOf(option),
  };
}

/** Moves `id` to the front of the recent list, capped and deduped. */
export function recordRecentModel(
  ids: readonly string[],
  id: string,
  limit: number = RECENT_MODEL_LIMIT
): string[] {
  const trimmed = id.trim();
  if (!trimmed) return ids.slice(0, limit);
  return [trimmed, ...ids.filter((entry) => entry !== trimmed)].slice(0, limit);
}

/** Reads the recent model ids, tolerating missing or corrupt storage. */
export function readRecentModels(storage?: RecentStorage | null): string[] {
  let target = storage;
  if (target === undefined) {
    try {
      target = typeof localStorage !== 'undefined' ? localStorage : null;
    } catch {
      target = null;
    }
  }
  if (!target) return [];
  try {
    const raw = target.getItem(RECENT_MODELS_KEY);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed
      .filter((entry): entry is string => typeof entry === 'string' && entry.trim().length > 0)
      .slice(0, RECENT_MODEL_LIMIT);
  } catch {
    return [];
  }
}

/** Writes the recent model ids, ignoring storage failures (private mode, quota). */
export function writeRecentModels(
  ids: readonly string[],
  storage?: RecentStorage | null
): void {
  let target = storage;
  if (target === undefined) {
    try {
      target = typeof localStorage !== 'undefined' ? localStorage : null;
    } catch {
      target = null;
    }
  }
  if (!target) return;
  try {
    target.setItem(RECENT_MODELS_KEY, JSON.stringify(ids.slice(0, RECENT_MODEL_LIMIT)));
  } catch {
    // Recent history is a convenience; storage errors must not break selection.
  }
}

/** Finds the catalog option for the saved id, if the engine still reports it. */
export function currentModelOption(
  models: readonly AgentModelOption[] | null | undefined,
  modelId: string | null | undefined
): AgentModelOption | undefined {
  const id = (modelId ?? '').trim();
  if (!id) return undefined;
  return (models ?? []).find((option) => option.id === id);
}

/** Label for the composer pill, falling back to the raw id when unbrowsed. */
export function modelOptionLabel(
  option: AgentModelOption | null | undefined,
  fallbackId: string
): string {
  return (option?.label ?? '').trim() || fallbackId;
}

/** Short label for the active thinking value. */
export function activeVariantLabel(thinking: string | null | undefined): string {
  return variantLabel(thinking);
}

/** Pill copy when a model advertises no thinking variants. */
export const REASONING_NOT_ADVERTISED = 'Default \u00b7 not advertised';

/** True when the model exposes no choices beyond the default. */
export function reasoningIsDefaultOnly(options: readonly string[]): boolean {
  return options.length <= 1;
}

/**
 * Strips provider-list prefixes such as `Default > ` from display labels; the
 * picker renders ids as the primary identity and only shows a differing label.
 */
export function cleanModelLabel(label: string | null | undefined): string {
  return (label ?? '')
    .replace(/^(?:default\s*[>\u203a\u00bb]\s*)+/i, '')
    .trim();
}

/** Drops blank ids and duplicate rows so each model id renders once. */
export function dedupeModelOptions(
  models: readonly AgentModelOption[]
): AgentModelOption[] {
  const seen = new Set<string>();
  const out: AgentModelOption[] = [];
  for (const option of models) {
    const id = (option.id ?? '').trim();
    if (!id || seen.has(id)) continue;
    seen.add(id);
    out.push({ ...option, id });
  }
  return out;
}

/** One single-select combobox row: id first, display name only when it differs. */
export interface ModelComboboxRow {
  id: string;
  secondary: string | null;
  provider: string;
  source: ModelSource;
}

/** Reshapes a model option for the combobox list and trigger. */
export function modelComboboxRow(option: AgentModelOption): ModelComboboxRow {
  const id = option.id.trim();
  const label = cleanModelLabel(option.label);
  return {
    id,
    secondary: label && label !== id ? label : null,
    provider: modelProviderLabel(option),
    source: modelSourceOf(option),
  };
}

/** Builds deduped combobox rows for models; each id appears exactly once. */
export function modelComboboxRows(models: readonly AgentModelOption[]): ModelComboboxRow[] {
  return dedupeModelOptions(models).map(modelComboboxRow);
}
