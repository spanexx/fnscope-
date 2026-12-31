/**
 * Pure Model & Runtime draft helpers: baseline capture, dirty comparison and
 * runtime option shaping. Kept DOM-free so the sticky footer state is testable.
 */
import type {
  AgentEnginesResponse,
  AgentRuntimePreference,
  AiSettings,
  AssistantCompactionMode,
  AssistantTokenCeiling,
  ToolMode,
} from '../types/index';
import { normalizeToolMode } from '../assistant/toolMode';
import { normalizeCompactionMode, normalizeTokenCeiling } from '../assistant/session';
import {
  normalizeAutoCompaction,
  normalizeCompactionBuffer,
  normalizeCompactionKeepTokens,
} from '../assistant/compactionFormat';

/** Header copy for the Model & Runtime tab. */
export const MODEL_TAB_HEADER = 'Default engine, tool transport, and active model.';

/** The editable fields owned by the Model & Runtime tab footer. */
export interface ModelTabDraft {
  baseUrl: string;
  model: string;
  thinking: string;
  modelSource: string;
  enrichScans: boolean;
  tokenCeiling: AssistantTokenCeiling;
  compactionMode: AssistantCompactionMode;
  autoCompaction: boolean;
  compactionBuffer: string;
  compactionKeepTokens: number;
  agentRuntime: AgentRuntimePreference;
  toolMode: ToolMode;
}

/** Normalizes loaded settings into the exact draft the tab edits. */
export function modelTabDraftFromSettings(settings: AiSettings): ModelTabDraft {
  const thinking = (settings.thinking ?? '').trim().toLowerCase();
  return {
    baseUrl: settings.baseUrl,
    model: settings.model,
    thinking: thinking || 'default',
    modelSource: settings.modelSource ?? '',
    enrichScans: settings.enrichScans,
    tokenCeiling: normalizeTokenCeiling(settings.tokenCeiling),
    compactionMode: normalizeCompactionMode(settings.compactionMode),
    autoCompaction: normalizeAutoCompaction(settings.autoCompaction),
    compactionBuffer: normalizeCompactionBuffer(settings.compactionBuffer),
    compactionKeepTokens: normalizeCompactionKeepTokens(settings.compactionKeepTokens),
    agentRuntime: settings.agentRuntimePreference ?? 'auto',
    toolMode: normalizeToolMode(settings.toolMode),
  };
}

/** Normalized comparison key; `default` and blank thinking are the same value. */
function draftKey(draft: ModelTabDraft): string {
  return JSON.stringify({
    baseUrl: draft.baseUrl.trim(),
    model: draft.model.trim(),
    thinking: draft.thinking === 'default' ? '' : draft.thinking.trim().toLowerCase(),
    modelSource: draft.modelSource.trim(),
    enrichScans: draft.enrichScans,
    tokenCeiling: normalizeTokenCeiling(draft.tokenCeiling),
    compactionMode: normalizeCompactionMode(draft.compactionMode),
    autoCompaction: normalizeAutoCompaction(draft.autoCompaction),
    compactionBuffer: normalizeCompactionBuffer(draft.compactionBuffer),
    compactionKeepTokens: normalizeCompactionKeepTokens(draft.compactionKeepTokens),
    agentRuntime: draft.agentRuntime.trim() || 'auto',
    toolMode: normalizeToolMode(draft.toolMode),
  });
}

/** True when any Model & Runtime field differs from the last loaded/saved view. */
export function modelTabDirty(draft: ModelTabDraft, baseline: ModelTabDraft): boolean {
  return draftKey(draft) !== draftKey(baseline);
}

/** Runtime choices: Auto + every registered engine, or the three built-ins. */
export function runtimeOptionsFor(
  engines: AgentEnginesResponse | null | undefined
): Array<{ id: string; label: string }> {
  if (engines && engines.engines.length > 0) {
    return [
      { id: 'auto', label: 'Auto' },
      ...engines.engines.map((engine) => ({ id: engine.id, label: engine.name })),
    ];
  }
  return [
    { id: 'auto', label: 'Auto' },
    { id: 'builtin', label: 'Built-in' },
    { id: 'opencode', label: 'OpenCode' },
  ];
}
