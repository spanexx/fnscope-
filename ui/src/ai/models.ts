/**
 * Pure model-picker rules shared by the AI Settings modal and the composer.
 * Kept DOM-free so search, grouping, source filtering and recent history stay unit-tested.
 */
import { normalizeThinking, thinkingOptions } from '../assistant/session';
import type { AgentModelOption, ProviderProfile } from '../types/index';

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

/** The composer trigger label; trailing "Free" is dropped when the badge shows it. */
export function composerModelTitle(
  option: Pick<AgentModelOption, 'id' | 'label' | 'free'>
): string {
  const cleaned = cleanModelLabel(option.label) || option.id.trim();
  if (option.free) {
    const stripped = cleaned.replace(/\s+free$/i, '').trim();
    if (stripped) return stripped;
  }
  return cleaned;
}

/** One single-select row in the composer model popover. */
export interface ComposerModelRow {
  id: string;
  title: string;
  showId: boolean;
  free: boolean;
}

/** Reshapes a model for the composer list: de-duplicated title, optional id line. */
export function composerModelRow(option: AgentModelOption): ComposerModelRow {
  const id = option.id.trim();
  const title = composerModelTitle(option) || id;
  return { id, title, showId: id !== title, free: option.free === true };
}

/** Models that belong to one saved provider profile tab. */
export function profileModelOptions(
  profile: Pick<ProviderProfile, 'name' | 'model' | 'models'>,
  catalog: readonly AgentModelOption[],
  includeModelId?: string | null
): AgentModelOption[] {
  const ids: string[] = [];
  const add = (value: string | null | undefined) => {
    const id = (value ?? '').trim();
    if (id && !ids.includes(id)) ids.push(id);
  };
  for (const id of profile.models ?? []) add(id);
  add(profile.model);
  add(includeModelId);
  const byId = new Map(catalog.map((option) => [option.id, option]));
  return ids.map((id) => {
    const found = byId.get(id);
    if (found) {
      return { ...found, provider: profile.name || found.provider };
    }
    return {
      id,
      label: id,
      provider: profile.name,
      source: 'provider',
      free: false,
      vision: false,
      thinking: [],
    };
  });
}

/** Resolves the real model list for the active composer profile or engine. */
export function composerPickerModels(input: {
  models: readonly AgentModelOption[];
  engineId?: string | null;
  profile?: Pick<ProviderProfile, 'name' | 'model' | 'models'> | null;
  selectedModel?: string;
  /** False while a non-active profile tab is pending activation. */
  includeSelected?: boolean;
}): AgentModelOption[] {
  const includeSelected = input.includeSelected !== false;
  if (input.profile) {
    // A profile tab only offers the models configured on that profile; the
    // committed model from another engine must never leak into its list.
    return profileModelOptions(input.profile, input.models);
  }
  const available = dedupeModelOptions(sourceModelsFor(input.models, input.engineId));
  const selectedId = (input.selectedModel ?? '').trim();
  if (includeSelected && selectedId && !available.some((option) => option.id === selectedId)) {
    const existing = input.models.find((option) => option.id === selectedId);
    available.unshift(
      existing ?? {
        id: selectedId,
        label: selectedId,
        provider: 'Current',
        source: 'provider',
        free: false,
        vision: false,
        thinking: [],
      }
    );
  }
  return available;
}

/** Sentence-case groups for the composer list; profile tabs keep one honest group. */
export function composerModelGroups(
  filtered: readonly AgentModelOption[],
  profileName?: string | null
): ModelGroup[] {
  if (profileName) {
    if (filtered.length === 0) return [];
    return [{ id: `profile:${profileName}`, label: profileName, models: [...filtered] }];
  }
  const groups = new Map<string, ModelGroup>();
  for (const option of filtered) {
    const label = modelProviderLabel(option);
    const id = `provider:${label}`;
    const group = groups.get(id) ?? { id, label, models: [] };
    group.models.push(option);
    groups.set(id, group);
  }
  return [...groups.values()];
}

/** Arrow-key wrap across the filtered composer model list. */
export function stepComposerIndex(current: number, delta: number, count: number): number {
  if (count <= 0) return 0;
  const start = Number.isFinite(current) ? Math.trunc(current) : 0;
  return (((start + delta) % count) + count) % count;
}

/** Trigger text always derives from the committed model + variant. */
export function composerTriggerText(
  option: AgentModelOption | null | undefined,
  fallbackId: string,
  thinking: string | null | undefined
): { title: string; reasoning: string; full: string } {
  const title = option
    ? composerModelTitle(option) || option.id
    : cleanModelLabel(fallbackId) || fallbackId.trim();
  const reasoning = activeVariantLabel(thinking);
  return { title, reasoning, full: `${title} \u00b7 ${reasoning}` };
}

/** Fixed popover placement: above the composer, wide, but never off-screen. */
export interface ComposerPopoverLayout {
  left: number;
  top?: number;
  bottom?: number;
  width: number;
  maxHeight: number;
  above: boolean;
}

/** Computes a single-column popover layout anchored to the composer form. */
export function composerPopoverLayout(
  formRect: { left: number; top: number; bottom: number; width: number },
  viewport: { width: number; height: number },
  gap = 6,
  margin = 8
): ComposerPopoverLayout {
  const desired = Math.round(formRect.width * 0.84);
  const maxWidth = Math.max(0, viewport.width - margin * 2);
  const width = Math.min(maxWidth, Math.max(Math.min(240, maxWidth), desired), formRect.width);
  const maxLeft = Math.max(margin, viewport.width - width - margin);
  const left = Math.min(Math.max(margin, formRect.left), maxLeft);
  const spaceAbove = formRect.top - gap - margin;
  const spaceBelow = viewport.height - formRect.bottom - gap - margin;
  const above = spaceAbove >= 220 || spaceAbove >= spaceBelow;
  const available = above ? spaceAbove : spaceBelow;
  const maxHeight = Math.max(160, Math.min(460, Math.floor(available)));
  return above
    ? {
        left,
        width,
        bottom: Math.max(margin, viewport.height - formRect.top + gap),
        maxHeight,
        above: true,
      }
    : {
        left,
        width,
        top: Math.max(margin, formRect.bottom + gap),
        maxHeight,
        above: false,
      };
}
