/**
 * Pure profile-aware model resolution for the composer and AI settings.
 * Keeps live provider catalog precedence separate from the generic model helpers.
 */
import type { AgentModelOption, ProviderProfile } from '../types/index';
import { dedupeModelOptions, modelSourceOf, sourceModelsFor } from './models';

/** Options for one saved provider profile tab, preferring live provider models when active. */
export function profileModelOptions(
  profile: Pick<ProviderProfile, 'name' | 'model' | 'models'>,
  catalog: readonly AgentModelOption[],
  includeModelId?: string | null,
  options: {
    liveProviderModels?: readonly AgentModelOption[];
    preferLive?: boolean;
  } = {}
): AgentModelOption[] {
  const ids: string[] = [];
  const add = (value: string | null | undefined) => {
    const id = (value ?? '').trim();
    if (id && !ids.includes(id)) ids.push(id);
  };
  const live = options.liveProviderModels ?? [];
  if (options.preferLive && live.length) {
    // Live catalog wins over stale saved ids from an old endpoint.
    for (const option of live) add(option.id);
  } else {
    for (const id of profile.models ?? []) add(id);
    add(profile.model);
  }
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
  /** Saved source hint for synthesizing a missing selected row. */
  selectedSource?: string;
  /** False while a non-active profile tab is pending activation. */
  includeSelected?: boolean;
  /** True when the profile is the currently active provider (not a pending tab preview). */
  profileActive?: boolean;
}): AgentModelOption[] {
  const includeSelected = input.includeSelected !== false;
  const selectedId = (input.selectedModel ?? '').trim();
  if (input.profile) {
    const selectedOption = input.models.find((option) => option.id === selectedId);
    const includeSelectedId =
      includeSelected && selectedId && modelSourceOf(selectedOption) !== 'opencode'
        ? selectedId
        : null;
    if (input.profileActive === false) {
      return profileModelOptions(input.profile, input.models, includeSelectedId);
    }
    // Catalog provider entries come from the live active endpoint, except the
    // saved active-profile rows appended by the server under the profile name.
    const liveProviderModels = dedupeModelOptions(
      sourceModelsFor(input.models, input.engineId).filter(
        (option) =>
          modelSourceOf(option) === 'provider' && option.provider !== input.profile?.name
      )
    );
    const savedIds = new Set(
      [...(input.profile.models ?? []), input.profile.model]
        .map((value) => (value ?? '').trim())
        .filter(Boolean)
    );
    // If the live endpoint reports ids the saved list never had, treat the
    // saved list as stale (e.g. a profile endpoint changed from Vercel to
    // OpenRouter); otherwise keep the saved fallback for offline/custom ids.
    const preferLive = liveProviderModels.some((option) => !savedIds.has(option.id));
    return profileModelOptions(input.profile, input.models, includeSelectedId, {
      liveProviderModels,
      preferLive,
    });
  }
  const available = dedupeModelOptions(sourceModelsFor(input.models, input.engineId));
  if (includeSelected && selectedId && !available.some((option) => option.id === selectedId)) {
    const existing = input.models.find((option) => option.id === selectedId);
    const selectedOpenCode = input.selectedSource === 'opencode';
    available.unshift(
      existing ?? {
        id: selectedId,
        label: selectedId,
        provider: selectedOpenCode ? 'OpenCode' : 'Current',
        source: selectedOpenCode ? 'opencode' : 'provider',
        free: false,
        vision: false,
        thinking: [],
      }
    );
  }
  return available;
}
