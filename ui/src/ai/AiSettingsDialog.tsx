import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertCircle,
  Bot,
  Brain,
  CheckCircle2,
  Cpu,
  Eye,
  HelpCircle,
  Loader2,
  PlugZap,
  Server,
  Settings2,
  Sparkles,
  X,
} from 'lucide-react';
import Button from '../components/Button';
import IconButton from '../components/IconButton';
import OperatorMark from '../components/OperatorMark';
import {
  activateProviderProfile,
  engineDescriptor,
  fetchAgentCatalog,
  fetchAgentEngines,
  fetchAiSettings,
  installOpencodeEngine,
  resetAiSettings,
  saveAiSettings,
  saveAssistantSessionSettings,
  testAi,
} from '../api';
import {
  COMPACTION_MODES,
  DEFAULT_COMPACTION_MODE,
  DEFAULT_TOKEN_CEILING,
  engineDisplayName,
  engineManagesOwnContext,
  normalizeThinking,
  PROMPT_BUDGET_LABEL,
  sessionSettingsFromAi,
  sessionSettingsPayload,
  thinkingOptions,
  TOKEN_CEILINGS,
} from '../assistant/session';
import type {
  AgentCatalogResponse,
  AgentEnginesResponse,
  AgentModelOption,
  AgentRuntimePreference,
  AiSettings,
  AssistantCompactionMode,
  AssistantTokenCeiling,
  ProviderProfile,
  ScopeDescriptor,
  ToolMode,
} from '../types/index';
import {
  TOOL_MODE_HELP,
  TOOL_MODE_LABEL,
  TOOL_MODES,
  toolModeBinaryStatus,
  toolModeEnvOverrideNote,
  toolModeSwitchWarning,
} from '../assistant/toolMode';
import { useFocusTrap } from '../state/useFocusTrap';
import ModelCombobox from './ModelCombobox';
import ProviderProfilesPanel from './ProviderProfilesPanel';
import { variantLabel } from './models';
import { findActiveProfile, providerHostLabel } from './profiles';
import {
  aiHeaderSubtitle,
  aiStatusPill,
  runtimeHelp,
} from './status';
import {
  MODEL_TAB_HEADER,
  modelTabDirty,
  modelTabDraftFromSettings,
  runtimeOptionsFor,
  type ModelTabDraft,
} from './settingsState';
import {
  AI_HELPER,
  AI_LABEL,
  Segmented,
  SettingsFooter,
  Switch,
  TabIntro,
} from './settingsUi';
import { REASONING_NOT_ADVERTISED, reasoningIsDefaultOnly } from './models';

interface AiSettingsDialogProps {
  open: boolean;
  onClose: () => void;
  /** Lets the assistant re-check capability after a save or reset. */
  onSaved: () => void;
  /** Active scope whose session receives the ceiling and compaction mode. */
  scope?: ScopeDescriptor | null;
  /** Tab shown when the dialog opens; defaults to Model & Runtime. */
  initialTab?: SettingsTab;
  /** Closes settings and opens the dedicated Watchers workspace dialog. */
  onOpenWatchers?: (watcherId?: string) => void;
}

type SettingsTab = 'model' | 'provider' | 'agents' | 'memory' | 'watchers';

interface NavItem {
  id: SettingsTab;
  label: string;
  description: string;
  icon: React.ComponentType<{ className?: string }>;
}

const NAV_ITEMS: readonly NavItem[] = [
  {
    id: 'model',
    label: 'Model & Runtime',
    description: MODEL_TAB_HEADER,
    icon: Sparkles,
  },
  {
    id: 'provider',
    label: 'Providers',
    description: 'Save reusable API endpoints, keys, and fetched model lists.',
    icon: Server,
  },
  {
    id: 'agents',
    label: 'Agents',
    description: 'Curated and custom engine adapters detected on this machine.',
    icon: Cpu,
  },
  {
    id: 'memory',
    label: 'Memory & Scans',
    description: 'Automatic enrichment, prompt budget and culture compaction.',
    icon: Brain,
  },
  {
    id: 'watchers',
    label: 'Watchers',
    description: 'Read-only background audit profiles for this project.',
    icon: Eye,
  },
];

/** Token budgets are rendered in the server's exact values. */
const CEILING_LABEL: Record<AssistantTokenCeiling, string> = {
  16000: '16K',
  50000: '50K',
  200000: '200K',
};

/** Who compacts culture notes once they outgrow their budget. */
const MODE_LABEL: Record<AssistantCompactionMode, string> = {
  deterministic: 'Deterministic',
  llm: 'LLM',
};

/** Tone classes for the single header pill. */
const PILL_TONE = {
  ok: 'border-ok/30 bg-ok/10 text-ok',
  info: 'border-info/30 bg-info/10 text-info',
  warn: 'border-warn/35 bg-warn/10 text-warn',
} as const;

/** Modern two-column settings dialog for the assistant, providers and watchers. */
export default function AiSettingsDialog({
  open,
  onClose,
  onSaved,
  scope = null,
  initialTab = 'model',
  onOpenWatchers,
}: AiSettingsDialogProps) {
  const dialogRef = useRef<HTMLElement>(null);
  const [tab, setTab] = useState<SettingsTab>('model');
  const [settings, setSettings] = useState<AiSettings | null>(null);
  const [baseUrl, setBaseUrl] = useState('');
  const [model, setModel] = useState('');
  const [thinking, setThinking] = useState('default');
  const [modelSource, setModelSource] = useState('');
  const [enrichScans, setEnrichScans] = useState(false);
  const [tokenCeiling, setTokenCeiling] = useState<AssistantTokenCeiling>(
    DEFAULT_TOKEN_CEILING
  );
  const [compactionMode, setCompactionMode] = useState<AssistantCompactionMode>(
    DEFAULT_COMPACTION_MODE
  );
  const [agentRuntime, setAgentRuntime] = useState<AgentRuntimePreference>('auto');
  const [toolMode, setToolMode] = useState<ToolMode>('mcp');
  const [engines, setEngines] = useState<AgentEnginesResponse | null>(null);
  const [catalog, setCatalog] = useState<AgentCatalogResponse | null>(null);
  const [loading, setLoading] = useState(false);
  const [saving, setSaving] = useState(false);
  const [testing, setTesting] = useState(false);
  const [installing, setInstalling] = useState(false);
  const [switchingProfile, setSwitchingProfile] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  useFocusTrap(dialogRef, open, onClose, { initialFocus: true, restoreFocus: true });

  function applySettings(loaded: AiSettings) {
    setSettings(loaded);
    setBaseUrl(loaded.baseUrl);
    setModel(loaded.model);
    setThinking(loaded.thinking?.trim() ? loaded.thinking.trim().toLowerCase() : 'default');
    setModelSource(loaded.modelSource ?? '');
    setEnrichScans(loaded.enrichScans);
    const budgets = sessionSettingsFromAi(loaded);
    setTokenCeiling(budgets.tokenCeiling);
    setCompactionMode(budgets.compactionMode);
    setAgentRuntime(loaded.agentRuntimePreference ?? 'auto');
    setToolMode(loaded.toolMode);
  }

  function refreshCatalog() {
    fetchAgentCatalog()
      .then((loaded) => setCatalog(loaded))
      .catch(() => {});
  }

  useEffect(() => {
    if (!open) return;
    const controller = new AbortController();
    setLoading(true);
    setError(null);
    setNotice(null);
    setTab(initialTab);
    fetchAiSettings(controller.signal)
      .then((loaded) => {
        if (controller.signal.aborted) return;
        applySettings(loaded);
        setError(loaded.error ?? null);
      })
      .catch((caught) => {
        if (controller.signal.aborted) return;
        setError(caught instanceof Error ? caught.message : String(caught));
      })
      .finally(() => {
        if (!controller.signal.aborted) setLoading(false);
      });
    return () => controller.abort();
  }, [open, initialTab]);

  useEffect(() => {
    if (!open) return undefined;
    const controller = new AbortController();
    fetchAgentEngines(controller.signal)
      .then((list) => {
        if (!controller.signal.aborted) setEngines(list);
      })
      .catch(() => {
        if (!controller.signal.aborted) setEngines(null);
      });
    return () => controller.abort();
  }, [open]);

  useEffect(() => {
    if (!open) return undefined;
    const controller = new AbortController();
    fetchAgentCatalog(controller.signal)
      .then((loaded) => {
        if (!controller.signal.aborted) setCatalog(loaded);
      })
      .catch(() => {
        if (!controller.signal.aborted) setCatalog(null);
      });
    return () => controller.abort();
  }, [open]);

  useEffect(() => {
    if (!catalog) return;
    const option = catalog.models.find((entry) => entry.id === model);
    setThinking((current) => normalizeThinking(current, thinkingOptions(option?.thinking)));
  }, [catalog, model]);

  const modelDraft: ModelTabDraft = useMemo(
    () => ({
      baseUrl,
      model,
      thinking,
      modelSource,
      enrichScans,
      tokenCeiling,
      compactionMode,
      agentRuntime,
      toolMode,
    }),
    [
      baseUrl,
      model,
      thinking,
      modelSource,
      enrichScans,
      tokenCeiling,
      compactionMode,
      agentRuntime,
      toolMode,
    ]
  );
  const modelBaseline = useMemo(
    () => (settings ? modelTabDraftFromSettings(settings) : null),
    [settings]
  );

  if (!open) return null;

  const busy = loading || saving || testing || installing || switchingProfile !== null;
  const pill = aiStatusPill(settings);
  const profiles = settings?.profiles ?? [];
  const activeProfile = findActiveProfile(profiles, settings?.activeProfileId);
  const currentNav = NAV_ITEMS.find((entry) => entry.id === tab) ?? NAV_ITEMS[0];
  const tabOwnsFooter = tab === 'provider';
  const modelDirty = modelBaseline ? modelTabDirty(modelDraft, modelBaseline) : false;

  const runtimeOptions = runtimeOptionsFor(engines);
  const opencodeEngine = engineDescriptor(engines?.engines, 'opencode');
  const activeEngine = engines?.engines.find((engine) => engine.active);
  const opencodeMissing = opencodeEngine !== undefined && !opencodeEngine.available;
  const effectiveEngineId =
    agentRuntime === 'auto'
      ? activeEngine?.id ?? settings?.agentRuntime ?? 'auto'
      : agentRuntime;
  const effectiveEngine = engines?.engines.find((engine) => engine.id === effectiveEngineId);
  const selectedModelOption =
    catalog?.models.find((option) => option.id === model) ?? undefined;
  const modelThinking = thinkingOptions(selectedModelOption?.thinking);
  const reasoningDefaultOnly = reasoningIsDefaultOnly(modelThinking);
  const selectedManagesOwnContext = engineManagesOwnContext(effectiveEngineId);
  const selectedEngineName = effectiveEngine?.name ?? engineDisplayName(effectiveEngineId);
  const host =
    typeof window !== 'undefined' && window.location?.host
      ? window.location.host
      : 'localhost';

  const browserModels: AgentModelOption[] = (() => {
    const base = catalog ? [...catalog.models] : [];
    // Always surface the active profile's saved model ids in the browser.
    if (activeProfile) {
      for (const id of activeProfile.models) {
        if (!base.some((entry) => entry.id === id)) {
          base.push({
            id,
            label: id,
            provider: activeProfile.name,
            source: 'provider',
            free: false,
            vision: false,
            thinking: [],
          });
        }
      }
    }
    if (model && !base.some((option) => option.id === model)) {
      base.unshift({
        id: model,
        label: model,
        provider: activeProfile?.name || 'Current',
        source: modelSource === 'opencode' ? 'opencode' : 'provider',
        free: false,
        vision: false,
        thinking: [],
      });
    }
    return base;
  })();

  async function handleQuickSwitchProfile(profile: ProviderProfile) {
    if (busy) return;
    setSwitchingProfile(profile.id);
    setError(null);
    setNotice(null);
    try {
      const updated = await activateProviderProfile(profile.id, {
        model: profile.model || undefined,
      });
      applySettings(updated);
      refreshCatalog();
      onSaved();
      setNotice(`Switched to ${profile.name} (${updated.model}).`);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setSwitchingProfile(null);
    }
  }

  async function handleInstallOpencode() {
    setInstalling(true);
    setError(null);
    setNotice(null);
    try {
      const list = await installOpencodeEngine();
      setEngines(list);
      onSaved();
      const installed = engineDescriptor(list.engines, 'opencode');
      setNotice(
        installed?.available
          ? 'OpenCode installed. Auto and OpenCode runtime choices are now available.'
          : 'Install finished, but OpenCode is still unavailable.'
      );
    } catch (caught) {
      console.error('[fnscope] installing OpenCode failed:', caught);
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setInstalling(false);
    }
  }

  async function runTest() {
    setTesting(true);
    try {
      const result = await testAi();
      if (result.ok) {
        setNotice(`Connected in ${Math.round(result.latencyMs)} ms.`);
        setError(null);
      } else {
        console.error('[fnscope] AI test failed:', result.error || result);
        setError(result.error || 'The model did not answer.');
      }
    } catch (caught) {
      console.error('[fnscope] AI test request failed:', caught);
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setTesting(false);
    }
  }

  function handleRevertChanges() {
    if (!settings) return;
    applySettings(settings);
    setError(null);
    setNotice(null);
  }

  async function handleSubmit(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (tabOwnsFooter || busy) return;
    setSaving(true);
    setError(null);
    setNotice(null);
    const budgets = sessionSettingsPayload(tokenCeiling, compactionMode);
    try {
      const saved = await saveAiSettings({
        baseUrl: baseUrl.trim(),
        model: model.trim(),
        thinking: thinking === 'default' ? '' : thinking,
        modelSource: modelSource || undefined,
        enrichScans,
        ...budgets,
        agentRuntime,
        toolMode,
      });
      applySettings(saved);
      onSaved();
      refreshCatalog();
      setSaving(false);
      if (scope && !scope.compatibility) {
        try {
          await saveAssistantSessionSettings(scope, budgets);
        } catch (caught) {
          console.warn('[fnscope] session settings were not applied:', caught);
        }
      }
      if (saved.agentRuntime === 'opencode') {
        setNotice('Saved. OpenCode is now the assistant runtime.');
      } else if (
        saved.agentRuntime &&
        saved.agentRuntime !== 'builtin' &&
        saved.agentRuntime !== 'auto'
      ) {
        setNotice(`Saved. ${engineDisplayName(saved.agentRuntime)} is now the assistant engine.`);
      } else if (saved.configured) {
        await runTest();
      } else {
        setNotice('Saved. Add a provider profile or API key to enable AI.');
      }
    } catch (caught) {
      console.error('[fnscope] saving AI settings failed:', caught);
      setError(caught instanceof Error ? caught.message : String(caught));
      setSaving(false);
    }
  }

  async function handleReset() {
    if (busy) return;
    if (
      !window.confirm(
        'Remove the saved AI settings and provider profiles? Environment variables or defaults will apply again.'
      )
    ) {
      return;
    }
    setSaving(true);
    setError(null);
    setNotice(null);
    try {
      const reset = await resetAiSettings();
      applySettings(reset);
      refreshCatalog();
      onSaved();
      setNotice('Saved settings removed.');
    } catch (caught) {
      console.error('[fnscope] resetting AI settings failed:', caught);
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setSaving(false);
    }
  }

  function renderModelTab() {
    const activeToolMode = settings?.toolMode ?? 'mcp';
    const toolModeWarning = toolModeSwitchWarning(toolMode, activeToolMode);
    const toolModeStatus = toolModeBinaryStatus({
      toolMode,
      cliAvailable: settings?.cliAvailable,
      cliBinary: settings?.cliBinary,
      cliReason: settings?.cliReason,
    });
    const toolModeEnvNote = toolModeEnvOverrideNote(settings?.toolModeEnvOverride);
    const runtimeNote = runtimeHelp(agentRuntime, effectiveEngine?.name);
    const rowClass =
      'grid gap-x-5 gap-y-2 py-3.5 sm:grid-cols-[168px_minmax(0,1fr)] sm:items-start';
    const rowLabel = 'pt-0.5 text-[13px] font-medium text-ink';

    return (
      <div className="space-y-3">
        {error ? (
          <div
            role="alert"
            className="flex items-start gap-2 rounded-md border border-err/35 bg-err/10 px-3 py-2 text-[12px] leading-5 text-ink"
          >
            <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-err" aria-hidden="true" />
            <span className="whitespace-pre-wrap">{error}</span>
          </div>
        ) : null}
        {notice ? (
          <div className="flex items-start gap-2 rounded-md border border-ok/35 bg-ok/10 px-3 py-2 text-[12px] leading-5 text-ink">
            <CheckCircle2 className="mt-0.5 h-3.5 w-3.5 shrink-0 text-ok" aria-hidden="true" />
            <span>{notice}</span>
          </div>
        ) : null}

        <div className="divide-y divide-line/70 border-y border-line/70" data-model-runtime-rows>
          <div className={rowClass}>
            <p className={rowLabel}>Provider profile</p>
            <div className="flex min-w-0 items-center justify-between gap-3">
              <div className="min-w-0">
                {profiles.length > 1 ? (
                  <select
                    aria-label="Active provider profile"
                    value={activeProfile?.id ?? ''}
                    disabled={busy}
                    onChange={(event) => {
                      const next = profiles.find((entry) => entry.id === event.target.value);
                      if (next) void handleQuickSwitchProfile(next);
                    }}
                    className="max-w-full cursor-pointer truncate border-0 bg-transparent p-0 font-mono text-[12.5px] text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40 disabled:opacity-45"
                  >
                    {profiles.map((profile) => (
                      <option key={profile.id} value={profile.id}>
                        {profile.name}
                      </option>
                    ))}
                  </select>
                ) : (
                  <p className="truncate font-mono text-[12.5px] text-ink">
                    {activeProfile ? activeProfile.name : providerHostLabel(baseUrl)}
                  </p>
                )}
                <p className="mt-0.5 truncate font-mono text-[11px] text-muted">
                  {activeProfile
                    ? providerHostLabel(activeProfile.baseUrl)
                    : baseUrl || 'No endpoint saved'}
                </p>
              </div>
              <button
                type="button"
                onClick={() => setTab('provider')}
                className="inline-flex shrink-0 items-center gap-1.5 rounded-md border border-line bg-transparent px-2.5 py-1 text-[12px] font-medium text-muted transition-colors hover:border-line-strong hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
              >
                <Settings2 className="h-3.5 w-3.5" aria-hidden="true" />
                Manage profiles
              </button>
            </div>
          </div>

          <div className={rowClass}>
            <p className={rowLabel}>Assistant runtime</p>
            <div className="min-w-0">
              <p className={AI_HELPER}>{runtimeNote}</p>
              <div className="mt-2">
                <Segmented
                  ariaLabel="Assistant runtime"
                  value={agentRuntime}
                  disabled={busy}
                  onChange={(value) => setAgentRuntime(value)}
                  options={runtimeOptions.map((runtime) => ({
                    value: runtime.id,
                    label: runtime.label,
                    title:
                      runtime.id === 'opencode' && opencodeMissing
                        ? 'OpenCode is not installed'
                        : undefined,
                  }))}
                />
              </div>
            </div>
          </div>

          <div className={rowClass}>
            <p className={rowLabel}>Tool mode</p>
            <div className="min-w-0">
              <p className={AI_HELPER}>{TOOL_MODE_HELP[toolMode]}</p>
              <div className="mt-2">
                <Segmented
                  ariaLabel="Tool mode"
                  value={toolMode}
                  disabled={busy}
                  onChange={(value) => setToolMode(value)}
                  options={TOOL_MODES.map((mode) => ({
                    value: mode,
                    label: TOOL_MODE_LABEL[mode],
                    title: TOOL_MODE_HELP[mode],
                  }))}
                />
              </div>
              {toolModeWarning ? (
                <p className="mt-1.5 text-[11.5px] leading-4 text-warn">{toolModeWarning}</p>
              ) : null}
              {toolModeStatus ? (
                <p
                  className={`mt-1 font-mono text-[10.5px] leading-4 ${
                    toolModeStatus.tone === 'ok' ? 'text-ok' : 'text-err'
                  }`}
                >
                  {toolModeStatus.text}
                </p>
              ) : null}
              {toolModeEnvNote ? (
                <p className="mt-1 font-mono text-[10.5px] leading-4 text-warn">
                  {toolModeEnvNote}
                </p>
              ) : null}
            </div>
          </div>

          <div className={rowClass}>
            <p className={rowLabel}>Model</p>
            <div className="min-w-0">
              <p className={AI_HELPER}>Active model for the selected runtime.</p>
              <div className="mt-2">
                <ModelCombobox
                  models={browserModels}
                  selectedModel={model}
                  selectedThinking={thinking}
                  engineId={effectiveEngineId}
                  disabled={busy}
                  onChoose={(choice) => {
                    setModel(choice.model);
                    setModelSource(choice.source);
                    const option = catalog?.models.find((entry) => entry.id === choice.model);
                    setThinking(
                      normalizeThinking(choice.thinking, thinkingOptions(option?.thinking))
                    );
                  }}
                />
              </div>
            </div>
          </div>

          <div className={rowClass}>
            <p className={rowLabel}>Reasoning effort</p>
            <div className="min-w-0">
              <p className={AI_HELPER}>
                Sent when the selected model advertises thinking variants.
              </p>
              <div className="mt-2">
                {reasoningDefaultOnly ? (
                  <span className="inline-flex items-center rounded-full border border-line/70 bg-raised px-2.5 py-1 font-mono text-[11px] text-muted">
                    {REASONING_NOT_ADVERTISED}
                  </span>
                ) : (
                  <Segmented
                    ariaLabel="Reasoning effort"
                    value={thinking}
                    disabled={busy}
                    onChange={(value) => setThinking(value)}
                    options={modelThinking.map((option) => ({
                      value: option,
                      label: variantLabel(option),
                    }))}
                  />
                )}
              </div>
            </div>
          </div>
        </div>
      </div>
    );
  }

  function renderAgentsTab() {
    const entries = catalog?.engines ?? [];
    return (
      <div className="space-y-3">
        {opencodeMissing ? (
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-md border border-accent/35 bg-accent/10 px-3 py-2.5">
            <div className="flex items-start gap-2.5">
              <Bot className="mt-0.5 h-4 w-4 shrink-0 text-accent" aria-hidden="true" />
              <div>
                <p className="text-[12.5px] font-medium text-ink">OpenCode is not installed</p>
                <p className="mt-0.5 text-[11.5px] text-muted">
                  Install the managed OpenCode sidecar for native streaming, approvals and UI tools.
                </p>
              </div>
            </div>
            <Button
              type="button"
              variant="primary"
              size="sm"
              disabled={busy}
              onClick={() => void handleInstallOpencode()}
            >
              {installing ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
              ) : (
                <PlugZap className="h-3.5 w-3.5" aria-hidden="true" />
              )}
              {installing ? 'Installing…' : 'Install OpenCode'}
            </Button>
          </div>
        ) : null}

        {entries.length > 0 ? (
          <ul className="divide-y divide-line/70 border-y border-line/70">
            {entries.map((entry) => {
              const caps = [
                entry.capabilities.streaming ? 'stream' : null,
                entry.capabilities.thoughts ? 'thoughts' : null,
                entry.capabilities.permissions ? 'approvals' : null,
                entry.capabilities.uiTools ? 'ui tools' : null,
                entry.capabilities.images ? 'vision' : null,
              ].filter((cap): cap is string => cap !== null);
              return (
                <li key={entry.id} className="py-3">
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <h4 className="truncate text-[13px] font-medium text-ink">
                          {entry.name}
                        </h4>
                        <span className="shrink-0 rounded border border-line bg-raised px-1.5 py-px font-mono text-[9.5px] text-faint">
                          {entry.curated ? 'curated' : 'custom'}
                        </span>
                        {caps.map((cap) => (
                          <span
                            key={cap}
                            className="rounded border border-line bg-raised px-1.5 py-0.5 font-mono text-[9.5px] text-muted"
                          >
                            {cap}
                          </span>
                        ))}
                      </div>
                      <p className="mt-1 text-[11.5px] leading-4 text-muted">{entry.description}</p>
                      <p className="mt-1 font-mono text-[10px] leading-4 text-faint">
                        {entry.available
                          ? entry.active
                            ? 'Active runtime'
                            : 'Available'
                          : entry.installHint}
                      </p>
                    </div>
                    {entry.available ? (
                      <CheckCircle2 className="mt-0.5 h-4 w-4 shrink-0 text-ok" aria-hidden="true" />
                    ) : (
                      <AlertCircle className="mt-0.5 h-4 w-4 shrink-0 text-faint" aria-hidden="true" />
                    )}
                  </div>
                </li>
              );
            })}
          </ul>
        ) : (
          <p className="border-y border-line/70 py-3 text-[12px] text-muted">
            No engine catalog entries reported yet.
          </p>
        )}
      </div>
    );
  }

  function renderMemoryTab() {
    const rowClass =
      'grid gap-x-5 gap-y-2 py-3.5 sm:grid-cols-[168px_minmax(0,1fr)] sm:items-start';
    const rowLabel = 'pt-0.5 text-[13px] font-medium text-ink';
    return (
      <div className="space-y-3">
        {error ? (
          <div
            role="alert"
            className="flex items-start gap-2 rounded-md border border-err/35 bg-err/10 px-3 py-2 text-[12px] leading-5 text-ink"
          >
            <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-err" aria-hidden="true" />
            <span className="whitespace-pre-wrap">{error}</span>
          </div>
        ) : null}
        {notice ? (
          <div className="flex items-start gap-2 rounded-md border border-ok/35 bg-ok/10 px-3 py-2 text-[12px] leading-5 text-ink">
            <CheckCircle2 className="mt-0.5 h-3.5 w-3.5 shrink-0 text-ok" aria-hidden="true" />
            <span>{notice}</span>
          </div>
        ) : null}

        <div className="divide-y divide-line/70 border-y border-line/70">
          <div className={rowClass}>
            <p className={rowLabel}>Automatic scan enrichment</p>
            <div className="flex min-w-0 items-center justify-between gap-4">
              <p className={AI_HELPER}>
                Generate function descriptions and step explanations automatically when running
                scans without <code className="font-mono text-[11px]">--enrich</code>.
              </p>
              <Switch
                checked={enrichScans}
                disabled={busy}
                onChange={(next) => setEnrichScans(next)}
                label="Use AI for scan enrichment"
              />
            </div>
          </div>

          <div className={rowClass}>
            <p className={rowLabel}>{PROMPT_BUDGET_LABEL}</p>
            <div className="min-w-0">
              {selectedManagesOwnContext ? (
                <p className={AI_HELPER}>
                  Context window is managed by {selectedEngineName}. fnscope&apos;s prompt budget
                  applies only when the Built-in engine is active.
                </p>
              ) : (
                <>
                  <div className="flex flex-wrap items-center justify-between gap-3">
                    <p className={`${AI_HELPER} flex items-center gap-1.5`}>
                      Caps working context tokens while preserving full history in SQLite.
                      <span
                        className="inline-flex text-faint"
                        title="Every message stays archived in SQLite; this caps the Built-in engine's working prompt budget."
                        aria-label="About the fnscope prompt budget"
                      >
                        <HelpCircle className="h-3.5 w-3.5" aria-hidden="true" />
                      </span>
                    </p>
                    <Segmented
                      ariaLabel="fnscope prompt budget"
                      value={String(tokenCeiling)}
                      disabled={busy}
                      onChange={(value) =>
                        setTokenCeiling(Number(value) as AssistantTokenCeiling)
                      }
                      options={TOKEN_CEILINGS.map((ceiling) => ({
                        value: String(ceiling),
                        label: CEILING_LABEL[ceiling],
                      }))}
                    />
                  </div>
                </>
              )}
            </div>
          </div>

          <div className={rowClass}>
            <p className={rowLabel}>Culture note compaction</p>
            <div className="flex min-w-0 flex-wrap items-center justify-between gap-3">
              <p className={AI_HELPER}>
                Choose how project memory condenses when notes outgrow their token budget.
              </p>
              <Segmented
                ariaLabel="Culture note compaction"
                value={compactionMode}
                disabled={busy}
                onChange={(value) => setCompactionMode(value as AssistantCompactionMode)}
                options={COMPACTION_MODES.map((mode) => ({
                  value: mode,
                  label: MODE_LABEL[mode],
                }))}
              />
            </div>
          </div>

          <div className={rowClass}>
            <p className={rowLabel}>Reset saved settings</p>
            <div className="flex min-w-0 flex-wrap items-center justify-between gap-3">
              <p className={AI_HELPER}>
                Remove saved browser settings and provider profiles; environment variables and
                defaults apply again.
              </p>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                onClick={() => void handleReset()}
                disabled={busy}
                title="Remove the saved browser settings"
              >
                Reset
              </Button>
            </div>
          </div>
        </div>
      </div>
    );
  }

  function renderParentFooter() {
    return (
      <SettingsFooter
        leftLabel="Revert changes"
        onLeft={handleRevertChanges}
        leftDisabled={!modelDirty || busy}
        dirty={modelDirty}
        busy={busy}
      >
        <Button
          type="button"
          variant="secondary"
          size="sm"
          disabled={busy || !settings?.configured}
          onClick={() => void runTest()}
        >
          {testing ? (
            <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
          ) : null}
          Test
        </Button>
        <Button type="submit" variant="primary" size="sm" disabled={busy}>
          {saving || testing ? (
            <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
          ) : (
            <PlugZap className="h-3.5 w-3.5" aria-hidden="true" />
          )}
          {saving ? 'Saving…' : testing ? 'Testing…' : 'Save & Test'}
        </Button>
      </SettingsFooter>
    );
  }

  const headerSubtitle = aiHeaderSubtitle({
    runtime: selectedEngineName,
    toolMode: TOOL_MODE_LABEL[toolMode],
    model: model || 'no model',
    host,
  });

  return (
    <div className="fixed inset-0 z-[70] grid place-items-center p-3 sm:p-6">
      <button
        type="button"
        className="absolute inset-0 bg-black/50 backdrop-blur-[1px]"
        aria-label="Close AI settings"
        onClick={onClose}
      />
      <section
        id="fnscope-ai-settings"
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="fnscope-ai-settings-title"
        className="relative flex h-[min(700px,calc(100dvh-1.5rem))] w-full max-w-[860px] flex-col overflow-hidden rounded-xl border border-line-strong bg-panel shadow-2xl"
      >
        <header className="flex shrink-0 items-center gap-3 border-b border-line bg-panel px-5 py-3.5">
          <span className="grid h-8 w-8 shrink-0 place-items-center rounded-lg border border-accent/30 bg-accent/10 text-accent">
            <OperatorMark size={16} />
          </span>
          <div className="min-w-0 flex-1">
            <div className="flex flex-wrap items-center gap-2">
              <h2 id="fnscope-ai-settings-title" className="text-[15px] font-semibold text-ink">
                AI Settings
              </h2>
              {pill ? (
                <span
                  className={`inline-flex min-w-0 items-center gap-1.5 rounded-full border px-2 py-0.5 font-mono text-[10px] ${PILL_TONE[pill.tone]}`}
                  title={pill.label}
                >
                  <span
                    className={`h-1.5 w-1.5 shrink-0 rounded-full ${
                      pill.tone === 'ok'
                        ? 'bg-ok'
                        : pill.tone === 'info'
                          ? 'bg-info'
                          : 'bg-warn'
                    }`}
                    aria-hidden="true"
                  />
                  <span className="truncate">{pill.label}</span>
                </span>
              ) : null}
            </div>
            <p className="truncate font-mono text-[10.5px] text-faint" title={headerSubtitle}>
              {headerSubtitle}
            </p>
          </div>
          <IconButton label="Close AI setup" size="sm" onClick={onClose}>
            <X className="h-4 w-4" aria-hidden="true" />
          </IconButton>
        </header>

        <form
          className="flex min-h-0 flex-1 flex-col sm:flex-row"
          onSubmit={(event) => void handleSubmit(event)}
        >
          <nav
            role="tablist"
            aria-label="AI settings sections"
            className="flex shrink-0 gap-1 overflow-x-auto border-b border-line bg-surface p-2 sm:w-[208px] sm:flex-col sm:overflow-y-auto sm:border-b-0 sm:border-r sm:p-3"
          >
            {NAV_ITEMS.map((entry) => {
              const Icon = entry.icon;
              const active = tab === entry.id;
              return (
                <button
                  key={entry.id}
                  type="button"
                  role="tab"
                  id={`fnscope-ai-tab-${entry.id}`}
                  aria-selected={active}
                  aria-controls={`fnscope-ai-panel-${entry.id}`}
                  onClick={() => {
                    if (entry.id === 'watchers' && onOpenWatchers) {
                      setError(null);
                      setNotice(null);
                      onOpenWatchers();
                      return;
                    }
                    setTab(entry.id);
                    setError(null);
                    setNotice(null);
                  }}
                  className={`relative flex shrink-0 items-center gap-2.5 rounded-md px-3 py-2 text-left text-[12.5px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 sm:w-full ${
                    active
                      ? 'bg-active/40 font-medium text-ink'
                      : 'text-muted hover:bg-raised/60 hover:text-ink'
                  }`}
                >
                  <span
                    className={`absolute left-0 top-1.5 bottom-1.5 w-[3px] rounded-r-full ${
                      active ? 'bg-accent' : 'bg-transparent'
                    }`}
                    aria-hidden="true"
                  />
                  <Icon
                    className={`h-4 w-4 shrink-0 ${active ? 'text-accent' : 'text-faint'}`}
                    aria-hidden="true"
                  />
                  <span className="truncate">{entry.label}</span>
                  {entry.id === 'provider' && profiles.length > 0 ? (
                    <span className="ml-auto rounded-full bg-panel px-1.5 py-px font-mono text-[9.5px] text-faint">
                      {profiles.length}
                    </span>
                  ) : null}
                </button>
              );
            })}
          </nav>

          <div
            role="tabpanel"
            id={`fnscope-ai-panel-${tab}`}
            aria-labelledby={`fnscope-ai-tab-${tab}`}
            className="flex min-h-0 min-w-0 flex-1 flex-col bg-panel"
          >
            {loading ? (
              <>
                <div className="flex flex-1 items-center justify-center gap-2.5 text-[13px] text-muted">
                  <Loader2 className="h-4 w-4 animate-spin text-accent" aria-hidden="true" />
                  Reading local AI settings…
                </div>
                {renderParentFooter()}
              </>
            ) : tab === 'provider' ? (
              <ProviderProfilesPanel
                settings={settings}
                onSettingsChange={(next) => {
                  applySettings(next);
                  refreshCatalog();
                }}
                onSaved={onSaved}
              />
            ) : tab === 'watchers' ? (
              <div className="flex min-h-0 min-w-0 flex-1 flex-col">
                <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4">
                  <TabIntro title="Watchers" description={currentNav.description} />
                  <p className="text-[12.5px] leading-5 text-muted">
                    Watcher profiles, transcripts and countdown controls live in the dedicated
                    Watchers workspace.
                  </p>
                  <div className="mt-3">
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      disabled={!onOpenWatchers}
                      onClick={() => onOpenWatchers?.()}
                    >
                      <Eye className="h-3.5 w-3.5" aria-hidden="true" />
                      Open Watchers
                    </Button>
                  </div>
                  {!onOpenWatchers ? (
                    <p className="mt-2 text-[11.5px] leading-4 text-muted">
                      Use the assistant sticker or a watcher link to open the workspace.
                    </p>
                  ) : null}
                </div>
              </div>
            ) : (
              <>
                <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4">
                  <TabIntro title={currentNav.label} description={currentNav.description} />
                  {tab === 'model' ? renderModelTab() : null}
                  {tab === 'agents' ? renderAgentsTab() : null}
                  {tab === 'memory' ? renderMemoryTab() : null}
                </div>
                {renderParentFooter()}
              </>
            )}
          </div>
        </form>
      </section>
    </div>
  );
}
