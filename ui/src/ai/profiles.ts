/**
 * Pure presentation and merge helpers for saved AI provider profiles.
 * Kept DOM-free so presets, host labels and model-list merging stay unit-tested.
 */
import type { ProviderProfile } from '../types/index';

/** Quick-fill endpoint presets for common OpenAI-compatible providers. */
export interface ProviderPreset {
  id: string;
  name: string;
  baseUrl: string;
  defaultModel: string;
  local: boolean;
}

/** Built-in presets users can tap when creating a new provider profile. */
export const PROVIDER_PRESETS: readonly ProviderPreset[] = [
  {
    id: 'openai',
    name: 'OpenAI',
    baseUrl: 'https://api.openai.com/v1',
    defaultModel: 'gpt-4o-mini',
    local: false,
  },
  {
    id: 'openrouter',
    name: 'OpenRouter',
    baseUrl: 'https://openrouter.ai/api/v1',
    defaultModel: 'openai/gpt-4o-mini',
    local: false,
  },
  {
    id: 'anthropic-compat',
    name: 'DeepSeek',
    baseUrl: 'https://api.deepseek.com/v1',
    defaultModel: 'deepseek-chat',
    local: false,
  },
  {
    id: 'ollama',
    name: 'Ollama',
    baseUrl: 'http://127.0.0.1:11434/v1',
    defaultModel: 'qwen2.5-coder',
    local: true,
  },
  {
    id: 'lmstudio',
    name: 'LM Studio',
    baseUrl: 'http://127.0.0.1:1234/v1',
    defaultModel: '',
    local: true,
  },
];

/** Extracts a concise hostname for profile cards without breaking on drafts. */
export function providerHostLabel(baseUrl: string): string {
  const trimmed = baseUrl.trim();
  if (!trimmed) return 'No endpoint';
  try {
    const parsed = new URL(trimmed);
    return parsed.host || trimmed;
  } catch {
    return trimmed;
  }
}

/** Short credential summary for a saved provider profile. */
export function profileKeyLabel(
  profile: Pick<ProviderProfile, 'apiKeySet' | 'apiKeyHint' | 'loopback'>
): string {
  if (profile.apiKeySet) {
    return profile.apiKeyHint ? `Key ${profile.apiKeyHint}` : 'Key saved';
  }
  return profile.loopback ? 'Local · no key' : 'No key';
}

/** Dedupes and trims model ids while preserving order (new entries appended). */
export function mergeProfileModels(
  existing: readonly string[],
  incoming: readonly string[]
): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const raw of [...existing, ...incoming]) {
    const trimmed = raw.trim();
    if (!trimmed || seen.has(trimmed)) continue;
    seen.add(trimmed);
    out.push(trimmed);
  }
  return out.slice(0, 200);
}

/** Returns the active profile record, when one matches `activeProfileId`. */
export function findActiveProfile(
  profiles: readonly ProviderProfile[] | undefined,
  activeProfileId: string | undefined
): ProviderProfile | null {
  if (!profiles?.length) return null;
  if (activeProfileId) {
    const match = profiles.find((profile) => profile.id === activeProfileId);
    if (match) return match;
  }
  return profiles.find((profile) => profile.active) ?? null;
}

/** One editable provider profile shape; model ids are kept separate from the default. */
export interface ProviderDraft {
  name: string;
  baseUrl: string;
  apiKey: string;
  clearApiKey: boolean;
  model: string;
  models: string[];
}

/** Blank draft, optionally seeded from the active endpoint/model. */
export function emptyProviderDraft(seed?: {
  baseUrl?: string;
  model?: string;
}): ProviderDraft {
  return {
    name: '',
    baseUrl: seed?.baseUrl ?? '',
    apiKey: '',
    clearApiKey: false,
    model: seed?.model ?? '',
    models: seed?.model ? [seed.model] : [],
  };
}

/** Editor draft initialized from one saved profile; key input always starts blank. */
export function providerDraftFromProfile(profile: ProviderProfile): ProviderDraft {
  return {
    name: profile.name,
    baseUrl: profile.baseUrl,
    apiKey: '',
    clearApiKey: false,
    model: profile.model,
    models: mergeProfileModels(profile.models, profile.model ? [profile.model] : []),
  };
}

/** Trailing slashes and case never decide whether a preset matches an URL. */
function baseUrlKey(value: string): string {
  return value.trim().replace(/\/+$/, '').toLowerCase();
}

/** Finds the preset matching the current base URL, or null for a custom endpoint. */
export function matchedProviderPreset(baseUrl: string): ProviderPreset | null {
  const key = baseUrlKey(baseUrl);
  if (!key) return null;
  return PROVIDER_PRESETS.find((preset) => baseUrlKey(preset.baseUrl) === key) ?? null;
}

/** Human label for the active preset chip; unmatched endpoints read as Custom. */
export function presetChipLabel(baseUrl: string): string {
  return matchedProviderPreset(baseUrl)?.name ?? 'Custom';
}

/**
 * Fills a draft from a preset chip. A null preset is the Custom chip: it keeps
 * the user's name/URL untouched so manual endpoints are never overwritten.
 */
export function applyProviderPreset(
  draft: ProviderDraft,
  preset: ProviderPreset | null
): ProviderDraft {
  if (!preset) return draft;
  const defaultModel = preset.defaultModel.trim();
  return {
    ...draft,
    name: preset.name,
    baseUrl: preset.baseUrl,
    model: defaultModel || draft.model,
    // A different provider's endpoint cannot inherit the previous provider's ids.
    models: defaultModel ? [defaultModel] : [],
  };
}

/** Updates the draft URL and clears saved model ids when the endpoint host changes. */
export function applyProviderBaseUrl(draft: ProviderDraft, nextUrl: string): ProviderDraft {
  const sameEndpoint =
    baseUrlKey(draft.baseUrl) === baseUrlKey(nextUrl) ||
    draft.baseUrl.trim().replace(/\/+$/, '').toLowerCase() ===
      nextUrl.trim().replace(/\/+$/, '').toLowerCase();
  if (sameEndpoint) return { ...draft, baseUrl: nextUrl };
  return { ...draft, baseUrl: nextUrl, models: [], model: '' };
}

/** Replaces saved model ids from a `/models` fetch, keeping the current id only when returned. */
export function applyFetchedModels(
  draft: ProviderDraft,
  fetched: readonly string[]
): ProviderDraft {
  const model = draft.model.trim();
  const nextModel = fetched.includes(model) ? model : fetched[0] || model;
  return { ...draft, models: mergeProfileModels([], fetched), model: nextModel };
}

/** Trimmed payload shape used to decide whether the editor has unsaved changes. */
export function providerDraftPayload(draft: ProviderDraft): {
  name: string;
  baseUrl: string;
  apiKey: string;
  clearApiKey: boolean;
  model: string;
  models: string[];
} {
  return {
    name: draft.name.trim(),
    baseUrl: draft.baseUrl.trim(),
    apiKey: draft.apiKey,
    clearApiKey: draft.clearApiKey,
    model: draft.model.trim(),
    models: mergeProfileModels(draft.models, draft.model.trim() ? [draft.model] : []),
  };
}

/** True when the editor differs from its baseline (saved profile or blank draft). */
export function providerDraftDirty(draft: ProviderDraft, baseline: ProviderDraft): boolean {
  return JSON.stringify(providerDraftPayload(draft)) !== JSON.stringify(providerDraftPayload(baseline));
}

/** Model-chip visibility: search wins, otherwise collapse long fetched lists. */
export const PROFILE_MODEL_COLLAPSE_LIMIT = 12;

export interface ProfileModelView {
  items: string[];
  total: number;
  hidden: number;
  searchable: boolean;
  collapsible: boolean;
}

/** Compact view over saved model ids so a 200-model fetch never explodes the panel. */
export function profileModelView(
  models: readonly string[],
  query: string,
  expanded: boolean,
  limit: number = PROFILE_MODEL_COLLAPSE_LIMIT
): ProfileModelView {
  const all = mergeProfileModels(models, []);
  const needle = query.trim().toLowerCase();
  const searchable = all.length > limit;
  const filtered = needle ? all.filter((id) => id.toLowerCase().includes(needle)) : all;
  const collapsible = !needle && all.length > limit;
  const items = needle || expanded ? filtered : filtered.slice(0, limit);
  return {
    items,
    total: all.length,
    hidden: Math.max(0, filtered.length - items.length),
    searchable,
    collapsible,
  };
}
