/**
 * Pure optimistic settings transforms shared by the provider and its tests.
 * Every switch returns the next AiSettings snapshot immediately; the network
 * save happens after the UI has already moved, and a failure restores this
 * captured snapshot.
 */
import type {
  AgentCatalogResponse,
  AgentRuntime,
  AiSettings,
  AiSettingsUpdate,
  AssistantEngineInfo,
  ProviderProfile,
  ToolMode,
} from '../types/index';
import { engineDisplayName } from '../assistant/session';
import { normalizeToolMode } from '../assistant/toolMode';

/** `default` and blank are the same persisted thinking value. */
export function normalizeThinkingValue(value: string | null | undefined): string {
  const token = (value ?? '').trim().toLowerCase();
  return token === 'default' ? '' : token;
}

/** Builds the full PUT payload from one settled or optimistic settings view. */
export function aiSettingsUpdateFrom(
  settings: AiSettings,
  overrides: Partial<AiSettingsUpdate> = {}
): AiSettingsUpdate {
  return {
    baseUrl: settings.baseUrl,
    model: settings.model,
    thinking: settings.thinking ?? '',
    modelSource: settings.modelSource || 'provider',
    enrichScans: settings.enrichScans,
    tokenCeiling: settings.tokenCeiling,
    compactionMode: settings.compactionMode,
    ...(settings.autoCompaction !== undefined ? { autoCompaction: settings.autoCompaction } : {}),
    ...(settings.compactionBuffer !== undefined
      ? { compactionBuffer: settings.compactionBuffer }
      : {}),
    ...(settings.compactionKeepTokens !== undefined
      ? { compactionKeepTokens: settings.compactionKeepTokens }
      : {}),
    agentRuntime: settings.agentRuntimePreference ?? 'auto',
    toolMode: normalizeToolMode(settings.toolMode),
    ...overrides,
  };
}

/** Optimistically moves model/source/thinking without waiting for the PUT. */
export function optimisticSettingsForModel(
  current: AiSettings,
  choice: { model: string; thinking: string; modelSource?: string }
): AiSettings {
  return {
    ...current,
    model: choice.model,
    thinking: normalizeThinkingValue(choice.thinking),
    modelSource: choice.modelSource || 'provider',
  };
}

/** Keeps the composer catalog's current row in lockstep with an optimistic model. */
export function optimisticCatalogForModel(
  catalog: AgentCatalogResponse | null,
  choice: { model: string; thinking: string; source?: string }
): AgentCatalogResponse | null {
  if (!catalog) return catalog;
  return {
    ...catalog,
    current: {
      model: choice.model,
      thinking: normalizeThinkingValue(choice.thinking),
      source: choice.source || catalog.current.source,
    },
  };
}

/** Optimistically switches the saved tool transport. */
export function optimisticSettingsForToolMode(current: AiSettings, mode: ToolMode): AiSettings {
  return { ...current, toolMode: normalizeToolMode(mode) };
}

/** Optimistically switches the saved runtime preference and explicit effective engine. */
export function optimisticSettingsForRuntime(
  current: AiSettings,
  preference: string
): AiSettings {
  const next = preference.trim() || 'auto';
  const effective = next === 'auto' ? current.agentRuntime : next;
  return {
    ...current,
    agentRuntimePreference: next,
    ...(effective ? { agentRuntime: effective } : {}),
  };
}

/** Optimistically mirrors a provider profile switch before the POST resolves. */
export function optimisticSettingsForProfile(
  current: AiSettings,
  profiles: readonly ProviderProfile[],
  profileId: string,
  model?: string
): AiSettings {
  const profile = profiles.find((entry) => entry.id === profileId);
  const nextModel = (model ?? profile?.model ?? current.model).trim() || current.model;
  return {
    ...current,
    ...(profile
      ? {
          baseUrl: profile.baseUrl || current.baseUrl,
          apiKeySet: profile.apiKeySet,
          apiKeyHint: profile.apiKeyHint,
          model: nextModel,
          thinking: normalizeThinkingValue(profile.thinking),
          modelSource: 'provider',
        }
      : { model: nextModel }),
    activeProfileId: profileId,
    profiles: (current.profiles ?? []).map((entry) => ({
      ...entry,
      active: entry.id === profileId,
    })),
  };
}

/** Header engine view resolved from saved preference first, then server descriptor. */
export interface AssistantEngineView {
  runtimeId: string | undefined;
  engineName: string;
  engineVersion: string;
  engineAvailable: boolean;
}

/**
 * Resolves the billing/header runtime pill. An explicit saved preference beats
 * a stale engineInfo response left over from the previous runtime, so switching
 * from OpenCode to Built-in clears the old pill before the next engine refetch.
 */
export function assistantEngineView(
  settings: AiSettings | null,
  engineInfo: AssistantEngineInfo | null,
  agentRuntime: AgentRuntime | null,
  configured: boolean | null
): AssistantEngineView {
  const preference = settings?.agentRuntimePreference ?? 'auto';
  const explicit = preference && preference !== 'auto' ? preference : '';
  const runtimeId =
    explicit || engineInfo?.engineId || settings?.agentRuntime || agentRuntime || undefined;
  const descriptor = explicit ? null : engineInfo?.engine ?? null;
  return {
    runtimeId,
    engineName: descriptor?.name ?? engineDisplayName(runtimeId),
    engineVersion: descriptor?.version ?? '',
    engineAvailable: descriptor ? descriptor.available : explicit ? true : configured !== false,
  };
}
