/**
 * State/action hook for one watcher profile editor draft: initial state from a saved
 * profile, engine/catalog fetches, derived model options, validation and persistence.
 */
import { useEffect, useMemo, useRef, useState } from 'react';
import {
  createWatcherProfile,
  deleteWatcherProfile,
  fetchAgentCatalog,
  fetchAgentEngines,
  updateWatcherProfile,
} from '../api';
import type { AgentCatalogResponse, AgentEnginesResponse } from '../types/index';
import { thinkingOptions } from '../assistant/session';
import { reasoningIsDefaultOnly } from '../ai/models';
import {
  WATCHER_MODES,
  countAllowedWatcherTools,
  watcherModeDimsSchedule,
  watcherToolGroups,
} from './rules';
import type { WatcherDraft } from './draft';
import {
  emptyWatcherDraft,
  watcherDraftDirty,
  watcherDraftFromProfile,
  watcherDraftPayload,
  watcherEngineChoices,
} from './draft';
import type { WatcherMode, WatcherProfileView } from './types';
import { READ_ONLY_WATCHER_TOOLS } from './tools';

export interface WatcherProfileEditorProps {
  /** Assistant model inherited when no watcher override is saved. */
  assistantModel?: string;
  /** Assistant reasoning inherited when no watcher override is saved. */
  assistantThinking?: string;
  /** Selected profile, or null when creating a fresh watcher. */
  profile: WatcherProfileView | null;
  /** Shared dialog busy key (`save`, `delete:<id>`, etc.). */
  busy: string | null;
  onBusyChange: (busy: string | null) => void;
  onProfileSaved: (profile: WatcherProfileView, created: boolean) => void;
  onProfileDeleted: (profile: WatcherProfileView) => void;
  onError: (message: string | null) => void;
  onNotice: (message: string | null) => void;
  onClearBanners: () => void;
}

export function useWatcherProfileEditor({
  assistantModel = '',
  assistantThinking = '',
  profile,
  busy,
  onBusyChange,
  onProfileSaved,
  onProfileDeleted,
  onError,
  onNotice,
  onClearBanners,
}: WatcherProfileEditorProps) {
  const [draft, setDraft] = useState<WatcherDraft>(() =>
    profile ? watcherDraftFromProfile(profile) : emptyWatcherDraft()
  );
  const [engines, setEngines] = useState<AgentEnginesResponse | null>(null);
  const [catalog, setCatalog] = useState<AgentCatalogResponse | null>(null);
  const [showTools, setShowTools] = useState(false);
  const [engineOpen, setEngineOpen] = useState(false);
  const engineRef = useRef<HTMLDivElement>(null);
  const creating = profile === null;

  useEffect(() => {
    const controller = new AbortController();
    fetchAgentEngines(controller.signal)
      .then((list) => {
        if (!controller.signal.aborted) setEngines(list);
      })
      .catch(() => {
        if (!controller.signal.aborted) setEngines(null);
      });
    fetchAgentCatalog(controller.signal)
      .then((loaded) => {
        if (!controller.signal.aborted) setCatalog(loaded);
      })
      .catch(() => {
        if (!controller.signal.aborted) setCatalog(null);
      });
    return () => controller.abort();
  }, []);

  useEffect(() => {
    if (!engineOpen) return undefined;
    const onPointerDown = (event: PointerEvent) => {
      if (!engineRef.current?.contains(event.target as Node)) setEngineOpen(false);
    };
    document.addEventListener('pointerdown', onPointerDown);
    return () => document.removeEventListener('pointerdown', onPointerDown);
  }, [engineOpen]);

  const baseline = profile ? watcherDraftFromProfile(profile) : emptyWatcherDraft();
  const dirty = watcherDraftDirty(draft, baseline);
  const allowedCount = countAllowedWatcherTools(draft.allowedTools);
  const toolGroups = useMemo(() => watcherToolGroups(READ_ONLY_WATCHER_TOOLS), []);
  const auditOnly = watcherModeDimsSchedule(draft.mode);
  const activeEngine = engines?.engines.find((engine) => engine.active);
  const modelEngineId = draft.engineId.trim() || activeEngine?.id || 'builtin';
  const inheritedModel = assistantModel.trim();
  const inheritedThinking = assistantThinking.trim();
  const effectiveModel = draft.model.trim() || inheritedModel;
  const effectiveModelOption = catalog?.models.find((option) => option.id === effectiveModel);
  const modelThinking = thinkingOptions(effectiveModelOption?.thinking);
  const reasoningDefaultOnly = reasoningIsDefaultOnly(modelThinking);
  const thinkingValue =
    draft.thinking && modelThinking.includes(draft.thinking) ? draft.thinking : 'default';
  const engineChoices = useMemo(
    () => watcherEngineChoices(engines, draft.engineId),
    [engines, draft.engineId]
  );
  const selectedEngineChoice =
    engineChoices.find((entry) => entry.id === draft.engineId) ?? engineChoices[0];

  function updateDraft(patch: Partial<WatcherDraft>) {
    setDraft((previous) => ({ ...previous, ...patch }));
  }

  function resetDraft() {
    setDraft(profile ? watcherDraftFromProfile(profile) : emptyWatcherDraft());
    setEngineOpen(false);
    onClearBanners();
  }

  async function saveProfile() {
    const name = draft.name.trim();
    if (!name) {
      onError('Watcher name is required.');
      return;
    }
    if (busy !== null) return;
    onBusyChange('save');
    onClearBanners();
    const body = watcherDraftPayload(draft);
    try {
      const saved = profile
        ? await updateWatcherProfile(profile.id, body)
        : await createWatcherProfile(body);
      setDraft(watcherDraftFromProfile(saved));
      onProfileSaved(saved, !profile);
    } catch (caught) {
      onError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      onBusyChange(null);
    }
  }

  async function deleteProfile() {
    if (busy !== null || !profile) return;
    if (
      !window.confirm(
        `Delete watcher "${profile.name}"? Its project state and open findings go with it.`
      )
    ) {
      return;
    }
    onBusyChange(`delete:${profile.id}`);
    onClearBanners();
    try {
      await deleteWatcherProfile(profile.id);
      onProfileDeleted(profile);
    } catch (caught) {
      onError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      onBusyChange(null);
    }
  }

  return {
    draft,
    setDraft,
    updateDraft,
    resetDraft,
    saveProfile,
    deleteProfile,
    engines,
    catalog,
    engineRef,
    engineOpen,
    setEngineOpen,
    creating,
    dirty,
    auditOnly,
    engineChoices,
    selectedEngineChoice,
    modelEngineId,
    inheritedModel,
    inheritedThinking,
    effectiveModelOption,
    modelThinking,
    reasoningDefaultOnly,
    thinkingValue,
    toolGroups,
    allowedCount,
  };
}
