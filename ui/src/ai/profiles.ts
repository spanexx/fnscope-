/**
 * Pure presentation and merge helpers for saved AI provider profiles.
 * Kept DOM-free so presets, host labels and model-list merging stay unit-tested.
 */
import type { ProviderProfile } from '../lib/types';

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
