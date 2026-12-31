/**
 * Owns the assistant's AI settings, health, catalog and runtime switching.
 *
 * Every quick switch updates local settings/catalog immediately, announces an
 * inline divider, persists through the API and rolls back on failure. A
 * BroadcastChannel notice keeps sibling assistant windows in sync.
 */
import { useCallback, useEffect, useRef, useState, type Dispatch, type SetStateAction } from 'react';
import {
  activateProviderProfile,
  fetchAgentCatalog,
  fetchAiSettings,
  fetchHealth,
  saveAiSettings,
} from '../api';
import type {
  AgentCatalogResponse,
  AgentRuntime,
  AgentRuntimePreference,
  AiSettings,
  ToolMode,
} from '../types/index';
import {
  broadcastAiSettingsChanged,
  createAiSyncSender,
  openAiSync,
} from '../ai/aiSync';
import {
  aiSettingsUpdateFrom,
  normalizeThinkingValue,
  optimisticCatalogForModel,
  optimisticSettingsForModel,
  optimisticSettingsForProfile,
  optimisticSettingsForRuntime,
  optimisticSettingsForToolMode,
} from '../ai/settingsOptimistic';
import { normalizeToolMode } from './toolMode';
import type { SwitchNoticeInput } from './switchNotices';

export interface AssistantAiOptions {
  aiRevision: number;
  announce(inputs: SwitchNoticeInput[]): number[];
  removeNotices(ids: number[]): void;
}

export interface AssistantAiRuntime {
  configured: boolean | null;
  setConfigured: Dispatch<SetStateAction<boolean | null>>;
  agentRuntime: AgentRuntime | null;
  aiSettings: AiSettings | null;
  catalog: AgentCatalogResponse | null;
  vision: boolean;
  /** Monotonic settings revision; panels refetch runtime/session state when it moves. */
  aiEpoch: number;
  saveModelChoice(model: string, thinking: string, source?: string): Promise<AiSettings>;
  activateProfile(profileId: string, model?: string): Promise<AiSettings>;
  saveToolMode(mode: ToolMode): Promise<AiSettings>;
  saveRuntimePreference(runtime: AgentRuntimePreference): Promise<AiSettings>;
}

interface AiSnapshot {
  settings: AiSettings | null;
  runtime: AgentRuntime | null;
  catalog: AgentCatalogResponse | null;
  vision: boolean;
}

/** Reads health/settings/catalog and exposes optimistic quick-switch actions. */
export function useAssistantAi({
  aiRevision,
  announce,
  removeNotices,
}: AssistantAiOptions): AssistantAiRuntime {
  const [configured, setConfigured] = useState<boolean | null>(null);
  const [agentRuntime, setAgentRuntimeState] = useState<AgentRuntime | null>(null);
  const [aiSettings, setAiSettingsState] = useState<AiSettings | null>(null);
  const [catalog, setCatalogState] = useState<AgentCatalogResponse | null>(null);
  const [vision, setVisionState] = useState(false);
  const [aiEpoch, setAiEpoch] = useState(0);
  const settingsRef = useRef<AiSettings | null>(null);
  const runtimeRef = useRef<AgentRuntime | null>(null);
  const catalogRef = useRef<AgentCatalogResponse | null>(null);
  const visionRef = useRef(false);
  const refreshGen = useRef(0);
  const mutationSeq = useRef(0);
  const senderRef = useRef('');

  if (!senderRef.current) senderRef.current = createAiSyncSender();

  const bumpEpoch = useCallback(() => setAiEpoch((value) => value + 1), []);

  const applySettings = useCallback((next: AiSettings | null) => {
    settingsRef.current = next;
    setAiSettingsState(next);
    const nextVision = next?.vision === true;
    visionRef.current = nextVision;
    setVisionState(nextVision);
  }, []);

  const applyRuntime = useCallback((next: AgentRuntime | null) => {
    runtimeRef.current = next;
    setAgentRuntimeState(next);
  }, []);

  const applyCatalog = useCallback((next: AgentCatalogResponse | null) => {
    catalogRef.current = next;
    setCatalogState(next);
  }, []);

  const capture = useCallback(
    (): AiSnapshot => ({
      settings: settingsRef.current,
      runtime: runtimeRef.current,
      catalog: catalogRef.current,
      vision: visionRef.current,
    }),
    []
  );

  const restore = useCallback(
    (snapshot: AiSnapshot) => {
      settingsRef.current = snapshot.settings;
      setAiSettingsState(snapshot.settings);
      runtimeRef.current = snapshot.runtime;
      setAgentRuntimeState(snapshot.runtime);
      catalogRef.current = snapshot.catalog;
      setCatalogState(snapshot.catalog);
      visionRef.current = snapshot.vision;
      setVisionState(snapshot.vision);
      bumpEpoch();
    },
    [bumpEpoch]
  );

  const refreshAll = useCallback(async () => {
    const generation = ++refreshGen.current;
    const health = fetchHealth()
      .then((value) => {
        if (generation !== refreshGen.current) return;
        setConfigured(value.assistant?.configured ?? null);
        if (value.assistant?.agentRuntime) applyRuntime(value.assistant.agentRuntime);
      })
      .catch(() => undefined);
    const settings = fetchAiSettings()
      .then((value) => {
        if (generation !== refreshGen.current) return;
        applySettings(value);
        if (value.agentRuntime) applyRuntime(value.agentRuntime);
      })
      .catch(() => undefined);
    const nextCatalog = fetchAgentCatalog()
      .then((value) => {
        if (generation === refreshGen.current) applyCatalog(value);
      })
      .catch(() => {
        // Keep the last catalog and current-row fallback; a failed probe is not fatal.
      });
    await Promise.allSettled([health, settings, nextCatalog]);
    if (generation === refreshGen.current) bumpEpoch();
  }, [applyCatalog, applyRuntime, applySettings, bumpEpoch]);

  // External saves bump aiRevision; sibling windows arrive over the sync channel.
  useEffect(() => {
    void refreshAll();
  }, [aiRevision, refreshAll]);

  useEffect(() => {
    const sync = openAiSync((message) => {
      if (message.sender && message.sender === senderRef.current) return;
      void refreshAll();
    });
    return () => sync.close();
  }, [refreshAll]);

  const refreshCatalogAfter = useCallback(
    (saved: AiSettings) => {
      void fetchAgentCatalog()
        .then((loaded) => applyCatalog(loaded))
        .catch(() => {
          const previous = catalogRef.current;
          if (!previous) return;
          applyCatalog({
            ...previous,
            current: {
              model: saved.model,
              thinking: saved.thinking ?? '',
              source: saved.modelSource,
            },
          });
        });
    },
    [applyCatalog]
  );

  const applySaved = useCallback(
    (saved: AiSettings) => {
      applySettings(saved);
      if (saved.agentRuntime) applyRuntime(saved.agentRuntime);
      refreshCatalogAfter(saved);
      bumpEpoch();
      broadcastAiSettingsChanged(senderRef.current);
    },
    [applyRuntime, applySettings, bumpEpoch, refreshCatalogAfter]
  );

  const saveModelChoice = useCallback(
    async (model: string, thinking: string, source?: string): Promise<AiSettings> => {
      const current = settingsRef.current;
      if (!current) throw new Error('AI settings are not loaded yet');
      const nextThinking = normalizeThinkingValue(thinking);
      const currentThinking = normalizeThinkingValue(current.thinking);
      const nextSource = source ?? (current.modelSource || 'provider');
      const currentSource = current.modelSource || 'provider';
      if (
        current.model === model &&
        currentThinking === nextThinking &&
        currentSource === nextSource
      ) {
        return current;
      }
      const snapshot = capture();
      const optimistic = optimisticSettingsForModel(current, {
        model,
        thinking: nextThinking,
        modelSource: nextSource,
      });
      const inputs: SwitchNoticeInput[] = [];
      if (current.model !== model) inputs.push({ kind: 'model', value: model });
      if (currentThinking !== nextThinking) {
        inputs.push({ kind: 'effort', value: nextThinking || 'default' });
      }
      const noticeIds = announce(inputs);
      const sequence = ++mutationSeq.current;
      refreshGen.current += 1;
      applySettings(optimistic);
      applyCatalog(
        optimisticCatalogForModel(catalogRef.current, {
          model,
          thinking: nextThinking,
          source: nextSource,
        })
      );
      bumpEpoch();
      try {
        const saved = await saveAiSettings(
          aiSettingsUpdateFrom(optimistic, {
            model,
            thinking: nextThinking,
            modelSource: nextSource,
          })
        );
        if (sequence === mutationSeq.current) {
          applySaved(saved);
        } else {
          broadcastAiSettingsChanged(senderRef.current);
        }
        return saved;
      } catch (caught) {
        if (sequence === mutationSeq.current) {
          restore(snapshot);
          removeNotices(noticeIds);
        }
        throw caught;
      }
    },
    [announce, applyCatalog, applySaved, applySettings, bumpEpoch, capture, removeNotices, restore]
  );

  const saveToolMode = useCallback(
    async (mode: ToolMode): Promise<AiSettings> => {
      const current = settingsRef.current;
      if (!current) throw new Error('AI settings are not loaded yet');
      if (current.toolModeEnvOverride) {
        throw new Error(
          'FNSCOPE_OPENCODE_TOOL_MODE is overriding the saved tool mode until the server restarts without it.'
        );
      }
      const nextMode = normalizeToolMode(mode);
      if (normalizeToolMode(current.toolMode) === nextMode) return current;
      const snapshot = capture();
      const optimistic = optimisticSettingsForToolMode(current, nextMode);
      const noticeIds = announce([{ kind: 'toolMode', value: nextMode }]);
      const sequence = ++mutationSeq.current;
      refreshGen.current += 1;
      applySettings(optimistic);
      bumpEpoch();
      try {
        const saved = await saveAiSettings(
          aiSettingsUpdateFrom(optimistic, { toolMode: nextMode })
        );
        if (sequence === mutationSeq.current) {
          applySaved(saved);
        } else {
          broadcastAiSettingsChanged(senderRef.current);
        }
        return saved;
      } catch (caught) {
        if (sequence === mutationSeq.current) {
          restore(snapshot);
          removeNotices(noticeIds);
        }
        throw caught;
      }
    },
    [announce, applySaved, applySettings, bumpEpoch, capture, removeNotices, restore]
  );

  const saveRuntimePreference = useCallback(
    async (runtime: AgentRuntimePreference): Promise<AiSettings> => {
      const current = settingsRef.current;
      if (!current) throw new Error('AI settings are not loaded yet');
      const preference = runtime.trim() || 'auto';
      if ((current.agentRuntimePreference ?? 'auto') === preference) return current;
      const snapshot = capture();
      const optimistic = optimisticSettingsForRuntime(current, preference);
      const noticeIds = announce([{ kind: 'runtime', value: preference }]);
      const sequence = ++mutationSeq.current;
      refreshGen.current += 1;
      applySettings(optimistic);
      if (optimistic.agentRuntime) applyRuntime(optimistic.agentRuntime);
      bumpEpoch();
      try {
        const saved = await saveAiSettings(
          aiSettingsUpdateFrom(optimistic, { agentRuntime: preference })
        );
        if (sequence === mutationSeq.current) {
          applySaved(saved);
        } else {
          broadcastAiSettingsChanged(senderRef.current);
        }
        return saved;
      } catch (caught) {
        if (sequence === mutationSeq.current) {
          restore(snapshot);
          removeNotices(noticeIds);
        }
        throw caught;
      }
    },
    [announce, applyRuntime, applySaved, applySettings, bumpEpoch, capture, removeNotices, restore]
  );

  const activateProfile = useCallback(
    async (profileId: string, model?: string): Promise<AiSettings> => {
      const current = settingsRef.current;
      if (!current) throw new Error('AI settings are not loaded yet');
      const profiles = current.profiles ?? [];
      const profile = profiles.find((entry) => entry.id === profileId);
      const snapshot = capture();
      const optimistic = optimisticSettingsForProfile(current, profiles, profileId, model);
      const inputs: SwitchNoticeInput[] = [
        { kind: 'profile', value: profile?.name ?? profileId },
      ];
      if (optimistic.model !== current.model) {
        inputs.push({ kind: 'model', value: optimistic.model });
      }
      const nextThinking = normalizeThinkingValue(optimistic.thinking);
      if (nextThinking !== normalizeThinkingValue(current.thinking)) {
        inputs.push({ kind: 'effort', value: nextThinking || 'default' });
      }
      const noticeIds = announce(inputs);
      const sequence = ++mutationSeq.current;
      refreshGen.current += 1;
      applySettings(optimistic);
      applyCatalog(
        optimisticCatalogForModel(catalogRef.current, {
          model: optimistic.model,
          thinking: optimistic.thinking ?? '',
          source: 'provider',
        })
      );
      bumpEpoch();
      try {
        const saved = await activateProviderProfile(profileId, model ? { model } : {});
        if (sequence === mutationSeq.current) {
          applySaved(saved);
        } else {
          broadcastAiSettingsChanged(senderRef.current);
        }
        return saved;
      } catch (caught) {
        if (sequence === mutationSeq.current) {
          restore(snapshot);
          removeNotices(noticeIds);
        }
        throw caught;
      }
    },
    [announce, applyCatalog, applySaved, applySettings, bumpEpoch, capture, removeNotices, restore]
  );

  return {
    configured,
    setConfigured,
    agentRuntime,
    aiSettings,
    catalog,
    vision,
    aiEpoch,
    saveModelChoice,
    activateProfile,
    saveToolMode,
    saveRuntimePreference,
  };
}
