import React, { useEffect, useRef, useState } from 'react';
import {
  AlertCircle,
  CheckCircle2,
  Eye,
  EyeOff,
  HelpCircle,
  Loader2,
  PlugZap,
  X,
} from 'lucide-react';
import Button from '../components/Button';
import IconButton from '../components/IconButton';
import OperatorMark from '../components/OperatorMark';
import {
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
import WatcherSettings from './WatcherSettings';
import { modelOptionLabel, variantLabel } from './models';
import { aiStatusPill, maskedKeyPlaceholder } from './status';

interface AiSettingsDialogProps {
  open: boolean;
  onClose: () => void;
  /** Lets the assistant re-check capability after a save or reset. */
  onSaved: () => void;
  /** Active scope whose session receives the ceiling and compaction mode. */
  scope?: ScopeDescriptor | null;
}

type SettingsTab = 'model' | 'provider' | 'memory' | 'watchers';

const TABS: Array<{ id: SettingsTab; label: string }> = [
  { id: 'model', label: 'Model' },
  { id: 'provider', label: 'Provider' },
  { id: 'memory', label: 'Memory' },
  { id: 'watchers', label: 'Watchers' },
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

/** One text field shape for the provider inputs. */
const FIELD =
  'h-9 w-full rounded-md border border-line bg-bg px-2.5 font-mono text-[12.5px] text-ink placeholder:text-faint focus-visible:border-accent/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/30';

/** Shared segmented-control button classes. */
function segmentClass(active: boolean): string {
  return `rounded-md px-2 py-0.5 text-[10.5px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40 ${
    active ? 'bg-accent font-medium text-accent-ink' : 'text-muted hover:text-ink'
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

/** Direct browser setup for the assistant and scan enrichment. */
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
  const [apiKey, setApiKey] = useState('');
  const [showKey, setShowKey] = useState(false);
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
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  useFocusTrap(dialogRef, open, onClose, { initialFocus: true, restoreFocus: true });

  useEffect(() => {
    if (!open) return;
    const controller = new AbortController();
    setLoading(true);
    setError(null);
    setNotice(null);
    setApiKey('');
    setTab('model');
    fetchAiSettings(controller.signal)
      .then((loaded) => {
        if (controller.signal.aborted) return;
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

  const busy = loading || saving || testing || installing;
  const pill = aiStatusPill(settings);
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
  const browserModels: AgentModelOption[] = catalog
    ? catalog.models.some((option) => option.id === model)
      ? catalog.models
      : model
        ? [
            {
              id: model,
              label: model,
              provider: 'Current',
              source: modelSource === 'opencode' ? 'opencode' : 'provider',
              free: false,
              vision: false,
              thinking: [],
            },
            ...catalog.models,
          ]
        : catalog.models
    : model
      ? [
          {
            id: model,
            label: model,
            provider: 'Current',
            source: modelSource === 'opencode' ? 'opencode' : 'provider',
            free: false,
            vision: false,
            thinking: [],
          },
        ]
      : [];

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
    // The Watchers tab owns its own save; Enter there must not save AI settings.
    if (tab === 'watchers' || busy) return;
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
        apiKey: apiKey.trim() || undefined,
        enrichScans,
        ...budgets,
        agentRuntime,
        toolMode,
      });
      setSettings(saved);
      setModelSource(saved.modelSource ?? '');
      setToolMode(saved.toolMode);
      setApiKey('');
      setShowKey(false);
      onSaved();
      setSaving(false);
      // ai.json is saved even when the scope has no session route.
      if (scope && !scope.compatibility) {
        try {
          await saveAssistantSessionSettings(scope, budgets);
        } catch (caught) {
          console.warn('[fnscope] session settings were not applied:', caught);
        }
      }
      if (saved.agentRuntime === 'opencode') {
        setNotice('Saved. OpenCode is now the assistant runtime.');
        setSaving(false);
      } else if (
        saved.agentRuntime &&
        saved.agentRuntime !== 'builtin' &&
        saved.agentRuntime !== 'auto'
      ) {
        setNotice(`Saved. ${engineDisplayName(saved.agentRuntime)} is now the assistant engine.`);
        setSaving(false);
      } else if (saved.configured) {
        await runTest();
      } else {
        setSaving(false);
        setNotice('Saved. Add an API key or use a local endpoint to enable AI.');
      }
    } catch (caught) {
      console.error('[fnscope] saving AI settings failed:', caught);
      setError(caught instanceof Error ? caught.message : String(caught));
      setSaving(false);
    }
  }

  async function handleReset() {
    if (busy) return;
    if (!window.confirm('Remove the saved AI settings? Environment variables or defaults will apply again.')) {
      return;
    }
    setSaving(true);
    setError(null);
    setNotice(null);
    try {
      const reset = await resetAiSettings();
      setSettings(reset);
      setBaseUrl(reset.baseUrl);
      setModel(reset.model);
      setThinking(reset.thinking?.trim() ? reset.thinking.trim().toLowerCase() : 'default');
      setModelSource(reset.modelSource ?? '');
      setApiKey('');
      setEnrichScans(reset.enrichScans);
      const budgets = sessionSettingsFromAi(reset);
      setTokenCeiling(budgets.tokenCeiling);
      setCompactionMode(budgets.compactionMode);
      setAgentRuntime(reset.agentRuntimePreference ?? 'auto');
      setToolMode(reset.toolMode);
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
        <div className="space-y-2 border-b border-line/60 pb-3">
          <div className="flex items-center justify-between gap-3">
            <div className="min-w-0">
              <p className="text-[9.5px] font-medium uppercase tracking-[0.14em] text-faint">
                Assistant runtime
              </p>
              <p className="mt-0.5 text-[10.5px] leading-4 text-muted">
                Auto uses OpenCode when installed; otherwise the built-in loop.
              </p>
            </div>
            <div className="inline-flex shrink-0 items-center gap-0.5 rounded-lg bg-bg p-0.5">
              {runtimeOptions.map((runtime) => (
                <button
                  key={runtime.id}
                  type="button"
                  aria-pressed={agentRuntime === runtime.id}
                  disabled={busy}
                  onClick={() => setAgentRuntime(runtime.id)}
                  title={
                    runtime.id === 'auto'
                      ? 'Use OpenCode when an OpenCode binary is available, otherwise built-in'
                      : runtime.id === 'opencode'
                        ? 'Run assistant turns through the local OpenCode sidecar'
                        : runtime.id === 'builtin'
                          ? 'Run assistant turns through the built-in Rust controller'
                          : `Run assistant turns through the ${runtime.label} engine adapter`
                  }
                  className={segmentClass(agentRuntime === runtime.id)}
                >
                  {runtime.label}
                </button>
              ))}
            </div>
          </div>
          <p className="font-mono text-[10px] leading-4 text-faint">
            Active: {selectedEngineName}
            {activeEngine?.binary ? ` · ${activeEngine.binary}` : ''}
            {!activeEngine && settings?.opencodeBinary
              ? ` · ${settings.opencodeBinary}`
              : ''}
            {settings?.opencodeAvailable === false && activeEngine?.id !== 'opencode'
              ? ' · OpenCode not found'
              : ''}
            {settings?.opencodeReason ? ` · ${settings.opencodeReason}` : ''}
          </p>
          {opencodeMissing ? (
            <button
              type="button"
              disabled={busy}
              onClick={() => void handleInstallOpencode()}
              className="inline-flex items-center gap-1.5 rounded-md border border-accent/40 bg-accent/10 px-2 py-1 text-[10.5px] font-medium text-accent transition-colors hover:bg-accent/15 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40"
            >
              {installing ? (
                <Loader2 className="h-3 w-3 animate-spin" aria-hidden="true" />
              ) : (
                <PlugZap className="h-3 w-3" aria-hidden="true" />
              )}
              {installing ? 'Installing OpenCode…' : 'Install OpenCode'}
            </button>
          ) : null}
        </div>

        <div className="space-y-2 border-b border-line/60 pb-3">
          <div className="flex items-center justify-between gap-3">
            <div className="min-w-0">
              <p className="text-[9.5px] font-medium uppercase tracking-[0.14em] text-faint">
                Tool mode
              </p>
              <p className="mt-0.5 text-[10.5px] leading-4 text-muted">
                {TOOL_MODE_HELP[toolMode]}
              </p>
            </div>
            <div className="inline-flex shrink-0 items-center gap-0.5 rounded-lg bg-bg p-0.5">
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
          </div>
          {toolModeWarning ? (
            <p className="rounded border border-warn/35 bg-warn/10 px-2 py-1 text-[10.5px] leading-4 text-warn">
              {toolModeWarning}
            </p>
          ) : null}
          {toolModeStatus ? (
            <p
              className={`font-mono text-[10px] leading-4 ${
                toolModeStatus.tone === 'ok' ? 'text-ok' : 'text-err'
              }`}
            >
              {toolModeStatus.text}
            </p>
          ) : null}
          {toolModeEnvNote ? (
            <p className="font-mono text-[10px] leading-4 text-warn">{toolModeEnvNote}</p>
          ) : null}
        </div>

        {catalog?.engines.length ? (
          <div className="space-y-1.5">
            <p className="text-[9.5px] font-medium uppercase tracking-[0.14em] text-faint">
              Agent catalog
            </p>
            <ul className="grid grid-cols-2 gap-1">
              {catalog.engines.map((entry) => (
                <li
                  key={entry.id}
                  className="flex min-w-0 items-start gap-1.5 rounded border border-line bg-bg/40 px-2 py-1.5 text-[10.5px] leading-4"
                >
                  <div className="min-w-0 flex-1">
                    <p className="flex min-w-0 items-center gap-1 font-medium text-ink">
                      <span className="truncate">{entry.name}</span>
                      <span className="shrink-0 font-mono text-[9px] text-faint">
                        {entry.curated ? 'curated' : 'custom'}
                      </span>
                    </p>
                    <p
                      className="truncate text-muted"
                      title={
                        entry.available
                          ? entry.active
                            ? 'Active'
                            : 'Available'
                          : entry.id === 'opencode'
                            ? 'Not installed yet.'
                            : entry.installed
                              ? 'Adapter command not found.'
                              : entry.installHint
                      }
                    >
                      {entry.available
                        ? entry.active
                          ? 'Active'
                          : 'Available'
                        : entry.id === 'opencode'
                          ? 'Not installed yet.'
                          : entry.installed
                            ? 'Adapter command not found.'
                            : entry.installHint}
                    </p>
                  </div>
                  {entry.available ? (
                    <CheckCircle2 className="mt-0.5 h-3 w-3 shrink-0 text-ok" aria-hidden="true" />
                  ) : (
                    <AlertCircle className="mt-0.5 h-3 w-3 shrink-0 text-faint" aria-hidden="true" />
                  )}
                </li>
              ))}
            </ul>
          </div>
        ) : null}

        <div className="space-y-2">
          <div className="flex items-center justify-between gap-2">
            <p className="text-[9.5px] font-medium uppercase tracking-[0.14em] text-faint">
              Model &amp; thinking
            </p>
            <span
              className="min-w-0 truncate font-mono text-[10px] text-faint"
              title={model}
            >
              {modelOptionLabel(selectedModelOption, model)} · {variantLabel(thinking)}
            </span>
          </div>
          <ModelBrowser
            className="h-[260px]"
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
          <div className="flex items-center justify-between gap-3">
            <span className="text-[12px] font-medium text-ink">Thinking</span>
            {modelThinking.length > 1 ? (
              <div className="inline-flex shrink-0 items-center gap-0.5 rounded-lg bg-bg p-0.5">
                {modelThinking.map((option) => (
                  <button
                    key={option}
                    type="button"
                    aria-pressed={thinking === option}
                    disabled={busy}
                    onClick={() => setThinking(option)}
                    title={
                      option === 'default'
                        ? 'Use the model provider default reasoning effort'
                        : `Request ${option} reasoning effort from the model`
                    }
                    className={segmentClass(thinking === option)}
                  >
                    {variantLabel(option)}
                  </button>
                ))}
              </div>
            ) : (
              <span className="font-mono text-[10.5px] text-faint">{variantLabel(thinking)}</span>
            )}
          </div>
        </div>
      </div>
    );
  }

  function renderProviderTab() {
    return (
      <div className="space-y-4">
        <p className="rounded border border-line bg-bg/40 px-2.5 py-2 text-[11px] leading-4 text-muted">
          The configured endpoint powers the Built-in engine and scan enrichment. OpenCode-native
          models use OpenCode&apos;s own provider configuration instead.
        </p>
        <label className="block">
          <span className="mb-1 flex items-center gap-1 text-[12px] font-medium text-ink">
            API URL
            <span
              className="inline-flex text-faint"
              title="The base URL before /chat/completions. Local examples: http://127.0.0.1:11434/v1 (Ollama) or http://127.0.0.1:1234/v1 (LM Studio)."
              aria-label="About the API URL"
            >
              <HelpCircle className="h-3 w-3" aria-hidden="true" />
            </span>
          </span>
          <input
            type="url"
            required
            value={baseUrl}
            onChange={(event) => setBaseUrl(event.target.value)}
            placeholder="https://api.openai.com/v1"
            spellCheck={false}
            autoComplete="url"
            className={FIELD}
          />
        </label>
        <label className="block">
          <span className="mb-1 block text-[12px] font-medium text-ink">API key</span>
          <span className="relative block">
            <input
              type={showKey ? 'text' : 'password'}
              value={apiKey}
              onChange={(event) => setApiKey(event.target.value)}
              placeholder={maskedKeyPlaceholder(settings)}
              spellCheck={false}
              autoComplete="new-password"
              className={`${FIELD} pr-8`}
            />
            <button
              type="button"
              onClick={() => setShowKey((visible) => !visible)}
              aria-label={showKey ? 'Hide API key' : 'Show API key'}
              title={showKey ? 'Hide API key' : 'Show API key'}
              className="absolute right-1 top-1/2 grid h-7 w-7 -translate-y-1/2 place-items-center rounded text-muted hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
            >
              {showKey ? (
                <EyeOff className="h-3.5 w-3.5" aria-hidden="true" />
              ) : (
                <Eye className="h-3.5 w-3.5" aria-hidden="true" />
              )}
            </button>
          </span>
        </label>
        <div className="rounded border border-line bg-bg/40 px-2.5 py-2 text-[11px] leading-4 text-muted">
          Current model:{' '}
          <span className="font-mono text-ink">{model || '—'}</span>
          {modelSource === 'opencode' ? (
            <span className="ml-1.5 rounded border border-accent/30 bg-accent/10 px-1 py-px font-mono text-[9.5px] text-accent">
              OpenCode
            </span>
          ) : null}
        </div>
      </div>
    );
  }

  function renderMemoryTab() {
    return (
      <div className="space-y-4">
        <div className="flex items-center justify-between gap-3">
          <div className="min-w-0">
            <p className="text-[12px] font-medium text-ink">Scan enrichment</p>
            <p className="mt-0.5 text-[10.5px] leading-4 text-muted">
              Auto-fill summaries when scanning
            </p>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={enrichScans}
            aria-label="Use AI for scan enrichment"
            disabled={busy}
            onClick={() => setEnrichScans((value) => !value)}
            title="Fill descriptions and step text automatically when --enrich is absent"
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

        {selectedManagesOwnContext ? (
          <div className="rounded border border-line bg-bg/50 px-2.5 py-2 text-[11px] leading-4 text-muted">
            <p className="font-medium text-ink">Context window managed by {selectedEngineName}</p>
            <p className="mt-0.5">fnscope&apos;s prompt budget applies only to the Built-in engine.</p>
          </div>
        ) : (
          <div className="flex items-center justify-between gap-3">
            <span className="flex items-center gap-1 text-[12px] font-medium text-ink">
              {PROMPT_BUDGET_LABEL}
              <span
                className="inline-flex text-faint"
                title="Every message stays archived in SQLite; this caps the Built-in engine's working prompt budget."
                aria-label="About the fnscope prompt budget"
              >
                <HelpCircle className="h-3 w-3" aria-hidden="true" />
              </span>
            </span>
            <div className="inline-flex items-center gap-0.5 rounded-lg bg-bg p-0.5">
              {TOKEN_CEILINGS.map((ceiling) => (
                <button
                  key={ceiling}
                  type="button"
                  aria-pressed={tokenCeiling === ceiling}
                  disabled={busy}
                  onClick={() => setTokenCeiling(ceiling)}
                  title={`Cap the Built-in engine's working prompt at ${ceiling.toLocaleString('en-US')} tokens`}
                  className={`${segmentClass(tokenCeiling === ceiling)} font-mono`}
                >
                  {CEILING_LABEL[ceiling]}
                </button>
              ))}
            </div>
          </div>
        )}

        <div className="flex items-center justify-between gap-3">
          <span className="text-[12px] font-medium text-ink">Compaction</span>
          <div className="inline-flex items-center gap-0.5 rounded-lg bg-bg p-0.5">
            {COMPACTION_MODES.map((mode) => (
              <button
                key={mode}
                type="button"
                aria-pressed={compactionMode === mode}
                disabled={busy}
                onClick={() => setCompactionMode(mode)}
                title={
                  mode === 'deterministic'
                    ? 'Keep the tested deterministic culture index'
                    : 'Ask the model for a short culture summary; deterministic notes remain the fallback'
                }
                className={segmentClass(compactionMode === mode)}
              >
                {MODE_LABEL[mode]}
              </button>
            ))}
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="fixed inset-0 z-[70] grid place-items-center p-3 sm:p-6">
      <button
        type="button"
        className="absolute inset-0 bg-black/45"
        aria-label="Close AI settings"
        onClick={onClose}
      />
      <section
        id="fnscope-ai-settings"
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="fnscope-ai-settings-title"
        className="relative flex max-h-[min(640px,calc(100dvh-1.5rem))] w-full max-w-[560px] flex-col overflow-hidden rounded-lg border border-line-strong bg-surface shadow-2xl"
      >
        <header className="flex shrink-0 items-center gap-2 border-b border-line/70 px-4 py-3">
          <span className="grid h-7 w-7 shrink-0 place-items-center rounded-full bg-accent/15 text-accent">
            <OperatorMark size={15} />
          </span>
          <h2 id="fnscope-ai-settings-title" className="text-[15px] font-medium text-ink">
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
          <IconButton label="Close AI setup" size="sm" className="ml-auto" onClick={onClose}>
            <X className="h-3.5 w-3.5" aria-hidden="true" />
          </IconButton>
        </header>

        <div
          role="tablist"
          aria-label="AI settings sections"
          className="flex shrink-0 items-center gap-1 border-b border-line/70 px-3 pt-1.5"
        >
          {TABS.map((entry) => (
            <button
              key={entry.id}
              type="button"
              role="tab"
              id={`fnscope-ai-tab-${entry.id}`}
              aria-selected={tab === entry.id}
              aria-controls={`fnscope-ai-panel-${entry.id}`}
              onClick={() => setTab(entry.id)}
              className={`-mb-px border-b-2 px-2.5 pb-1.5 pt-0.5 text-[11.5px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                tab === entry.id
                  ? 'border-accent text-ink'
                  : 'border-transparent text-muted hover:text-ink'
              }`}
            >
              {entry.label}
            </button>
          ))}
        </div>

        {loading ? (
          <div className="flex flex-1 items-center gap-2 px-4 py-8 text-[13px] text-muted">
            <Loader2 className="h-4 w-4 animate-spin text-accent" aria-hidden="true" />
            Reading local AI settings…
          </div>
        ) : (
          <form className="flex min-h-0 flex-1 flex-col" onSubmit={(event) => void handleSubmit(event)}>
            <div
              role="tabpanel"
              id={`fnscope-ai-panel-${tab}`}
              aria-labelledby={`fnscope-ai-tab-${tab}`}
              className="min-h-0 flex-1 overflow-y-auto p-4"
            >
              {tab === 'model' ? renderModelTab() : null}
              {tab === 'provider' ? renderProviderTab() : null}
              {tab === 'memory' ? renderMemoryTab() : null}
              {tab === 'watchers' ? <WatcherSettings scope={scope} /> : null}
            </div>

            {tab === 'watchers' ? null : (
              <footer className="shrink-0 space-y-2 border-t border-line/70 px-4 py-3">
                {error ? (
                  <div
                    role="alert"
                    className="flex items-start gap-2 rounded-md border border-err/35 bg-err/10 px-2.5 py-2 text-[12px] leading-5 text-ink"
                  >
                    <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-err" aria-hidden="true" />
                    <span className="whitespace-pre-wrap">{error}</span>
                  </div>
                ) : null}

                {notice ? (
                  <div className="flex items-start gap-2 rounded-md border border-ok/35 bg-ok/10 px-2.5 py-2 text-[12px] leading-5 text-ink">
                    <CheckCircle2 className="mt-0.5 h-3.5 w-3.5 shrink-0 text-ok" aria-hidden="true" />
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
                  <Button type="submit" variant="primary" size="sm" disabled={busy}>
                    {saving || testing ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
                    ) : (
                      <PlugZap className="h-3.5 w-3.5" aria-hidden="true" />
                    )}
                    {saving ? 'Saving…' : testing ? 'Testing…' : 'Save & Test'}
                  </Button>
                </div>
              </footer>
            )}
          </form>
        )}
      </section>
    </div>
  );
}
