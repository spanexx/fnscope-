import React, { useEffect, useRef, useState } from 'react';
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
} from '../lib/types';
import {
  TOOL_MODE_HELP,
  TOOL_MODE_LABEL,
  TOOL_MODES,
  toolModeBinaryStatus,
  toolModeEnvOverrideNote,
  toolModeSwitchWarning,
} from '../lib/toolMode';
import { useFocusTrap } from '../state/useFocusTrap';
import ModelBrowser from './ModelBrowser';
import ProviderProfilesPanel from './ProviderProfilesPanel';
import WatcherSettings from './WatcherSettings';
import { modelOptionLabel, variantLabel } from './models';
import { findActiveProfile, providerHostLabel } from './profiles';
import { aiStatusPill } from './status';

interface AiSettingsDialogProps {
  open: boolean;
  onClose: () => void;
  /** Lets the assistant re-check capability after a save or reset. */
  onSaved: () => void;
  /** Active scope whose session receives the ceiling and compaction mode. */
  scope?: ScopeDescriptor | null;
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
    description: 'Active engine, tool mode, model and reasoning effort.',
    icon: Sparkles,
  },
  {
    id: 'provider',
    label: 'Providers',
    description: 'Save reusable API endpoints, keys and fetched model lists.',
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

/** Assistant runtime choices shown in the setup dialog. */
const RUNTIME_OPTIONS: AgentRuntimePreference[] = ['auto', 'opencode', 'builtin'];

const RUNTIME_LABEL: Record<AgentRuntimePreference, string> = {
  auto: 'Auto',
  opencode: 'OpenCode',
  builtin: 'Built-in',
};

/** Shared segmented-control button classes. */
function segmentClass(active: boolean): string {
  return `rounded-md px-2.5 py-1 text-[11px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40 ${
    active ? 'bg-accent font-medium text-accent-ink shadow-sm' : 'text-muted hover:text-ink'
  }`;
}

/** Tone classes for the single header pill. */
const PILL_TONE = {
  ok: 'border-ok/30 bg-ok/10 text-ok',
  info: 'border-info/30 bg-info/10 text-info',
  warn: 'border-warn/35 bg-warn/10 text-warn',
} as const;

const DOT_TONE = {
  ok: 'bg-ok',
  info: 'bg-info',
  warn: 'bg-warn',
} as const;

/** Modern two-column settings dialog for the assistant, providers and watchers. */
export default function AiSettingsDialog({
  open,
  onClose,
  onSaved,
  scope = null,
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
    setTab('model');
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
  }, [open]);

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

  if (!open) return null;

  const busy = loading || saving || testing || installing || switchingProfile !== null;
  const pill = aiStatusPill(settings);
  const profiles = settings?.profiles ?? [];
  const activeProfile = findActiveProfile(profiles, settings?.activeProfileId);
  const currentNav = NAV_ITEMS.find((entry) => entry.id === tab) ?? NAV_ITEMS[0];
  const tabOwnsFooter = tab === 'provider' || tab === 'watchers';

  const runtimeOptions: Array<{ id: string; label: string }> =
    engines && engines.engines.length
      ? [
          { id: 'auto', label: 'Auto' },
          ...engines.engines.map((engine) => ({
            id: engine.id,
            label: engine.name,
          })),
        ]
      : RUNTIME_OPTIONS.map((runtime) => ({
          id: runtime,
          label: RUNTIME_LABEL[runtime] ?? runtime,
        }));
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
  const selectedManagesOwnContext = engineManagesOwnContext(effectiveEngineId);
  const selectedEngineName = effectiveEngine?.name ?? engineDisplayName(effectiveEngineId);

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

    return (
      <div className="space-y-4">
        <div className="space-y-3 rounded-lg border border-line bg-bg/35 p-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <p className="text-[12.5px] font-medium text-ink">Active provider profile</p>
              <p className="text-[11px] text-muted">
                {activeProfile
                  ? `${activeProfile.name} · ${providerHostLabel(activeProfile.baseUrl)}`
                  : providerHostLabel(baseUrl)}
              </p>
            </div>
            <button
              type="button"
              onClick={() => setTab('provider')}
              className="rounded-md border border-line bg-surface px-2.5 py-1 text-[11px] font-medium text-muted transition-colors hover:border-line-strong hover:text-ink"
            >
              Manage profiles
            </button>
          </div>
          {profiles.length > 0 ? (
            <div className="flex flex-wrap gap-1.5">
              {profiles.map((profile) => {
                const isActive = activeProfile?.id === profile.id;
                return (
                  <button
                    key={profile.id}
                    type="button"
                    disabled={busy}
                    onClick={() => void handleQuickSwitchProfile(profile)}
                    className={`inline-flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-[11px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:opacity-45 ${
                      isActive
                        ? 'border-accent/50 bg-accent/15 font-medium text-ink'
                        : 'border-line bg-surface text-muted hover:border-line-strong hover:text-ink'
                    }`}
                  >
                    <span
                      className={`h-1.5 w-1.5 rounded-full ${isActive ? 'bg-accent' : 'bg-faint'}`}
                      aria-hidden="true"
                    />
                    {switchingProfile === profile.id ? (
                      <Loader2 className="h-3 w-3 animate-spin" aria-hidden="true" />
                    ) : null}
                    <span>{profile.name}</span>
                  </button>
                );
              })}
            </div>
          ) : null}
        </div>

        <div className="grid gap-3 rounded-lg border border-line bg-bg/35 p-4 lg:grid-cols-2">
          <div className="space-y-2">
            <p className="font-mono text-[10px] font-medium uppercase tracking-[0.12em] text-faint">
              Assistant runtime
            </p>
            <div className="inline-flex flex-wrap items-center gap-0.5 rounded-lg border border-line/70 bg-bg p-0.5">
              {runtimeOptions.map((runtime) => (
                <button
                  key={runtime.id}
                  type="button"
                  aria-pressed={agentRuntime === runtime.id}
                  disabled={busy}
                  onClick={() => setAgentRuntime(runtime.id)}
                  className={segmentClass(agentRuntime === runtime.id)}
                >
                  {runtime.label}
                </button>
              ))}
            </div>
            <p className="font-mono text-[10px] leading-4 text-faint">
              Active: {selectedEngineName}
              {activeEngine?.binary ? ` · ${activeEngine.binary}` : ''}
              {!activeEngine && settings?.opencodeBinary
                ? ` · ${settings.opencodeBinary}`
                : ''}
            </p>
          </div>

          <div className="space-y-2">
            <p className="font-mono text-[10px] font-medium uppercase tracking-[0.12em] text-faint">
              Tool mode
            </p>
            <div className="inline-flex flex-wrap items-center gap-0.5 rounded-lg border border-line/70 bg-bg p-0.5">
              {TOOL_MODES.map((mode) => (
                <button
                  key={mode}
                  type="button"
                  aria-pressed={toolMode === mode}
                  disabled={busy}
                  onClick={() => setToolMode(mode)}
                  title={TOOL_MODE_HELP[mode]}
                  className={segmentClass(toolMode === mode)}
                >
                  {TOOL_MODE_LABEL[mode]}
                </button>
              ))}
            </div>
            <p className="text-[10.5px] leading-4 text-muted">{TOOL_MODE_HELP[toolMode]}</p>
          </div>

          {toolModeWarning ? (
            <p className="rounded-md border border-warn/35 bg-warn/10 px-2.5 py-1.5 text-[11px] leading-4 text-warn lg:col-span-2">
              {toolModeWarning}
            </p>
          ) : null}
          {toolModeStatus ? (
            <p
              className={`font-mono text-[10px] leading-4 lg:col-span-2 ${
                toolModeStatus.tone === 'ok' ? 'text-ok' : 'text-err'
              }`}
            >
              {toolModeStatus.text}
            </p>
          ) : null}
          {toolModeEnvNote ? (
            <p className="font-mono text-[10px] leading-4 text-warn lg:col-span-2">
              {toolModeEnvNote}
            </p>
          ) : null}
        </div>

        <div className="space-y-2.5 rounded-lg border border-line bg-bg/35 p-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <p className="font-mono text-[10px] font-medium uppercase tracking-[0.12em] text-faint">
              Model &amp; reasoning
            </p>
            <span
              className="min-w-0 truncate rounded-md border border-line bg-surface px-2 py-0.5 font-mono text-[10.5px] text-ink"
              title={model}
            >
              {modelOptionLabel(selectedModelOption, model || '—')} · {variantLabel(thinking)}
            </span>
          </div>
          <ModelBrowser
            className="h-[300px]"
            models={browserModels}
            selectedModel={model}
            selectedThinking={thinking}
            engineId={effectiveEngineId}
            onChoose={(choice) => {
              setModel(choice.model);
              setModelSource(choice.source);
              const option = catalog?.models.find((entry) => entry.id === choice.model);
              setThinking(normalizeThinking(choice.thinking, thinkingOptions(option?.thinking)));
            }}
          />
          <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
            <div>
              <span className="text-[12px] font-medium text-ink">Reasoning effort</span>
              <p className="text-[10.5px] text-muted">
                Sent when the selected model advertises thinking variants.
              </p>
            </div>
            {modelThinking.length > 1 ? (
              <div className="inline-flex shrink-0 items-center gap-0.5 rounded-lg border border-line/70 bg-bg p-0.5">
                {modelThinking.map((option) => (
                  <button
                    key={option}
                    type="button"
                    aria-pressed={thinking === option}
                    disabled={busy}
                    onClick={() => setThinking(option)}
                    className={segmentClass(thinking === option)}
                  >
                    {variantLabel(option)}
                  </button>
                ))}
              </div>
            ) : (
              <span className="font-mono text-[11px] text-faint">{variantLabel(thinking)}</span>
            )}
          </div>
        </div>
      </div>
    );
  }

  function renderAgentsTab() {
    const entries = catalog?.engines ?? [];
    return (
      <div className="space-y-4">
        {opencodeMissing ? (
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-accent/35 bg-accent/10 p-4">
            <div className="flex items-start gap-2.5">
              <Bot className="mt-0.5 h-4 w-4 shrink-0 text-accent" aria-hidden="true" />
              <div>
                <p className="text-[12.5px] font-medium text-ink">OpenCode is not installed</p>
                <p className="mt-0.5 text-[11px] text-muted">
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
          <div className="grid gap-3 sm:grid-cols-2">
            {entries.map((entry) => {
              const caps = [
                entry.capabilities.streaming ? 'stream' : null,
                entry.capabilities.thoughts ? 'thoughts' : null,
                entry.capabilities.permissions ? 'approvals' : null,
                entry.capabilities.uiTools ? 'ui tools' : null,
                entry.capabilities.images ? 'vision' : null,
              ].filter((cap): cap is string => cap !== null);
              return (
                <article
                  key={entry.id}
                  className={`flex flex-col gap-2.5 rounded-lg border p-4 ${
                    entry.active
                      ? 'border-accent/45 bg-accent/5'
                      : 'border-line bg-bg/35'
                  }`}
                >
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0">
                      <div className="flex items-center gap-1.5">
                        <h4 className="truncate text-[13px] font-medium text-ink">{entry.name}</h4>
                        <span className="shrink-0 rounded border border-line bg-surface px-1.5 py-px font-mono text-[9px] text-faint">
                          {entry.curated ? 'curated' : 'custom'}
                        </span>
                      </div>
                      <p className="mt-1 text-[11px] leading-4 text-muted">{entry.description}</p>
                    </div>
                    {entry.available ? (
                      <CheckCircle2 className="mt-0.5 h-4 w-4 shrink-0 text-ok" aria-hidden="true" />
                    ) : (
                      <AlertCircle className="mt-0.5 h-4 w-4 shrink-0 text-faint" aria-hidden="true" />
                    )}
                  </div>
                  <div className="flex flex-wrap gap-1">
                    {caps.map((cap) => (
                      <span
                        key={cap}
                        className="rounded border border-line bg-surface px-1.5 py-0.5 font-mono text-[9.5px] text-muted"
                      >
                        {cap}
                      </span>
                    ))}
                  </div>
                  <p className="border-t border-line/60 pt-2 font-mono text-[10px] leading-4 text-faint">
                    {entry.available
                      ? entry.active
                        ? 'Active runtime'
                        : 'Available'
                      : entry.installHint}
                  </p>
                </article>
              );
            })}
          </div>
        ) : (
          <p className="rounded-lg border border-line bg-bg/35 px-4 py-3 text-[12px] text-muted">
            No engine catalog entries reported yet.
          </p>
        )}
      </div>
    );
  }

  function renderMemoryTab() {
    return (
      <div className="space-y-4">
        <div className="flex items-center justify-between gap-4 rounded-lg border border-line bg-bg/35 p-4">
          <div className="min-w-0">
            <p className="text-[13px] font-medium text-ink">Automatic scan enrichment</p>
            <p className="mt-0.5 text-[11.5px] leading-5 text-muted">
              Generate function descriptions and step explanations automatically when running
              scans without <code className="font-mono text-[10.5px]">--enrich</code>.
            </p>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={enrichScans}
            aria-label="Use AI for scan enrichment"
            disabled={busy}
            onClick={() => setEnrichScans((value) => !value)}
            className={`relative h-5 w-9 shrink-0 rounded-full border transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40 ${
              enrichScans ? 'border-accent bg-accent' : 'border-line bg-bg'
            }`}
          >
            <span
              aria-hidden="true"
              className={`absolute top-1/2 h-3.5 w-3.5 -translate-y-1/2 rounded-full transition-all ${
                enrichScans ? 'left-[18px] bg-accent-ink' : 'left-0.5 bg-faint'
              }`}
            />
          </button>
        </div>

        <div className="space-y-4 rounded-lg border border-line bg-bg/35 p-4">
          {selectedManagesOwnContext ? (
            <div className="rounded-md border border-line bg-surface/60 px-3 py-2.5 text-[11.5px] leading-5 text-muted">
              <p className="font-medium text-ink">
                Context window managed by {selectedEngineName}
              </p>
              <p className="mt-0.5">
                fnscope&apos;s prompt budget applies only when the Built-in engine is active.
              </p>
            </div>
          ) : (
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div>
                <span className="flex items-center gap-1.5 text-[13px] font-medium text-ink">
                  {PROMPT_BUDGET_LABEL}
                  <span
                    className="inline-flex text-faint"
                    title="Every message stays archived in SQLite; this caps the Built-in engine's working prompt budget."
                    aria-label="About the fnscope prompt budget"
                  >
                    <HelpCircle className="h-3.5 w-3.5" aria-hidden="true" />
                  </span>
                </span>
                <p className="mt-0.5 text-[11.5px] text-muted">
                  Caps working context tokens while preserving full history in SQLite.
                </p>
              </div>
              <div className="inline-flex items-center gap-0.5 rounded-lg border border-line/70 bg-bg p-0.5">
                {TOKEN_CEILINGS.map((ceiling) => (
                  <button
                    key={ceiling}
                    type="button"
                    aria-pressed={tokenCeiling === ceiling}
                    disabled={busy}
                    onClick={() => setTokenCeiling(ceiling)}
                    className={`${segmentClass(tokenCeiling === ceiling)} font-mono`}
                  >
                    {CEILING_LABEL[ceiling]}
                  </button>
                ))}
              </div>
            </div>
          )}

          <div className="flex flex-wrap items-center justify-between gap-3 border-t border-line/60 pt-4">
            <div>
              <p className="text-[13px] font-medium text-ink">Culture note compaction</p>
              <p className="mt-0.5 text-[11.5px] text-muted">
                Choose how project memory condenses when notes outgrow their token budget.
              </p>
            </div>
            <div className="inline-flex items-center gap-0.5 rounded-lg border border-line/70 bg-bg p-0.5">
              {COMPACTION_MODES.map((mode) => (
                <button
                  key={mode}
                  type="button"
                  aria-pressed={compactionMode === mode}
                  disabled={busy}
                  onClick={() => setCompactionMode(mode)}
                  className={segmentClass(compactionMode === mode)}
                >
                  {MODE_LABEL[mode]}
                </button>
              ))}
            </div>
          </div>
        </div>
      </div>
    );
  }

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
        className="relative flex h-[min(700px,calc(100dvh-1.5rem))] w-full max-w-[860px] flex-col overflow-hidden rounded-xl border border-line-strong bg-surface shadow-2xl"
      >
        <header className="flex shrink-0 items-center gap-3 border-b border-line bg-bg px-5 py-3.5">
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
                    className={`h-1.5 w-1.5 shrink-0 rounded-full ${DOT_TONE[pill.tone]}`}
                    aria-hidden="true"
                  />
                  <span className="truncate">{pill.label}</span>
                </span>
              ) : null}
            </div>
            <p className="truncate font-mono text-[10.5px] text-faint">
              {activeProfile ? `${activeProfile.name} · ` : ''}
              {model || 'no model'} · {providerHostLabel(baseUrl)}
            </p>
          </div>
          <IconButton label="Close AI setup" size="sm" onClick={onClose}>
            <X className="h-4 w-4" aria-hidden="true" />
          </IconButton>
        </header>

        {loading ? (
          <div className="flex flex-1 items-center justify-center gap-2.5 text-[13px] text-muted">
            <Loader2 className="h-4 w-4 animate-spin text-accent" aria-hidden="true" />
            Reading local AI settings…
          </div>
        ) : (
          <form
            className="flex min-h-0 flex-1 flex-col sm:flex-row"
            onSubmit={(event) => void handleSubmit(event)}
          >
            <nav
              role="tablist"
              aria-label="AI settings sections"
              className="flex shrink-0 gap-1 overflow-x-auto border-b border-line bg-bg/60 p-2 sm:w-[208px] sm:flex-col sm:overflow-y-auto sm:border-b-0 sm:border-r sm:p-3"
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
                      setTab(entry.id);
                      setError(null);
                      setNotice(null);
                    }}
                    className={`flex shrink-0 items-center gap-2.5 rounded-lg px-3 py-2 text-left text-[12px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 sm:w-full ${
                      active
                        ? 'bg-accent/15 font-medium text-ink shadow-sm ring-1 ring-accent/25'
                        : 'text-muted hover:bg-raised/70 hover:text-ink'
                    }`}
                  >
                    <Icon
                      className={`h-4 w-4 shrink-0 ${active ? 'text-accent' : 'text-faint'}`}
                    />
                    <span className="truncate">{entry.label}</span>
                    {entry.id === 'provider' && profiles.length > 0 ? (
                      <span className="ml-auto rounded-full bg-bg px-1.5 py-px font-mono text-[9.5px] text-faint">
                        {profiles.length}
                      </span>
                    ) : null}
                  </button>
                );
              })}
            </nav>

            <div className="flex min-h-0 min-w-0 flex-1 flex-col">
              <div
                role="tabpanel"
                id={`fnscope-ai-panel-${tab}`}
                aria-labelledby={`fnscope-ai-tab-${tab}`}
                className="min-h-0 flex-1 overflow-y-auto p-5"
              >
                <div className="mb-4 border-b border-line/60 pb-3">
                  <h3 className="text-[14px] font-semibold text-ink">{currentNav.label}</h3>
                  <p className="mt-0.5 text-[11.5px] text-muted">{currentNav.description}</p>
                </div>

                {tab === 'model' ? renderModelTab() : null}
                {tab === 'provider' ? (
                  <ProviderProfilesPanel
                    settings={settings}
                    onSettingsChange={(next) => {
                      applySettings(next);
                      refreshCatalog();
                    }}
                    onSaved={onSaved}
                  />
                ) : null}
                {tab === 'agents' ? renderAgentsTab() : null}
                {tab === 'memory' ? renderMemoryTab() : null}
                {tab === 'watchers' ? <WatcherSettings scope={scope} /> : null}
              </div>

              {tabOwnsFooter ? null : (
                <footer className="shrink-0 space-y-2 border-t border-line bg-bg/70 px-5 py-3">
                  {error ? (
                    <div
                      role="alert"
                      className="flex items-start gap-2 rounded-lg border border-err/35 bg-err/10 px-3 py-2 text-[12px] leading-5 text-ink"
                    >
                      <AlertCircle
                        className="mt-0.5 h-3.5 w-3.5 shrink-0 text-err"
                        aria-hidden="true"
                      />
                      <span className="whitespace-pre-wrap">{error}</span>
                    </div>
                  ) : null}

                  {notice ? (
                    <div className="flex items-start gap-2 rounded-lg border border-ok/35 bg-ok/10 px-3 py-2 text-[12px] leading-5 text-ink">
                      <CheckCircle2
                        className="mt-0.5 h-3.5 w-3.5 shrink-0 text-ok"
                        aria-hidden="true"
                      />
                      <span>{notice}</span>
                    </div>
                  ) : null}

                  <div className="flex items-center justify-between gap-2">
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
                    <div className="flex items-center gap-2">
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
                    </div>
                  </div>
                </footer>
              )}
            </div>
          </form>
        )}
      </section>
    </div>
  );
}
