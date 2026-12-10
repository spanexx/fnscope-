import React, { useEffect, useRef, useState } from 'react';
import {
  AlertCircle,
  Bot,
  CheckCircle2,
  Eye,
  EyeOff,
  KeyRound,
  Loader2,
  PlugZap,
  RotateCcw,
  X,
} from 'lucide-react';
import Badge from '../components/Badge';
import Button from '../components/Button';
import IconButton from '../components/IconButton';
import {
  fetchAiSettings,
  resetAiSettings,
  saveAiSettings,
  saveAssistantSessionSettings,
  testAi,
} from '../api';
import {
  COMPACTION_MODES,
  DEFAULT_COMPACTION_MODE,
  DEFAULT_TOKEN_CEILING,
  sessionSettingsFromAi,
  sessionSettingsPayload,
  TOKEN_CEILINGS,
} from '../assistant/session';
import type {
  AiSettings,
  AssistantCompactionMode,
  AssistantTokenCeiling,
  ScopeDescriptor,
} from '../lib/types';
import { useFocusTrap } from '../state/useFocusTrap';

interface AiSettingsDialogProps {
  open: boolean;
  onClose: () => void;
  /** Lets the assistant re-check capability after a save or reset. */
  onSaved: () => void;
  /** Active scope whose session receives the ceiling and compaction mode. */
  scope?: ScopeDescriptor | null;
}

const SOURCE_LABEL: Record<AiSettings['source'], string> = {
  saved: 'Saved in browser',
  environment: 'Environment variables',
  defaults: 'Built-in defaults',
};

/** Token budgets are rendered in the server's exact values. */
const CEILING_LABEL: Record<AssistantTokenCeiling, string> = {
  16000: '16K',
  50000: '50K',
  100000: '100K',
};

/** Who compacts culture notes once they outgrow their budget. */
const MODE_LABEL: Record<AssistantCompactionMode, string> = {
  deterministic: 'Deterministic',
  llm: 'LLM',
};

/** Direct browser setup for the assistant and scan enrichment. */
export default function AiSettingsDialog({
  open,
  onClose,
  onSaved,
  scope = null,
}: AiSettingsDialogProps) {
  const dialogRef = useRef<HTMLElement>(null);
  const [settings, setSettings] = useState<AiSettings | null>(null);
  const [baseUrl, setBaseUrl] = useState('');
  const [model, setModel] = useState('');
  const [apiKey, setApiKey] = useState('');
  const [showKey, setShowKey] = useState(false);
  const [enrichScans, setEnrichScans] = useState(false);
  const [tokenCeiling, setTokenCeiling] = useState<AssistantTokenCeiling>(
    DEFAULT_TOKEN_CEILING
  );
  const [compactionMode, setCompactionMode] = useState<AssistantCompactionMode>(
    DEFAULT_COMPACTION_MODE
  );
  const [loading, setLoading] = useState(false);
  const [saving, setSaving] = useState(false);
  const [testing, setTesting] = useState(false);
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
    fetchAiSettings(controller.signal)
      .then((loaded) => {
        if (controller.signal.aborted) return;
        setSettings(loaded);
        setBaseUrl(loaded.baseUrl);
        setModel(loaded.model);
        setEnrichScans(loaded.enrichScans);
        const budgets = sessionSettingsFromAi(loaded);
        setTokenCeiling(budgets.tokenCeiling);
        setCompactionMode(budgets.compactionMode);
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

  if (!open) return null;

  const busy = loading || saving || testing;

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
    if (busy) return;
    setSaving(true);
    setError(null);
    setNotice(null);
    const budgets = sessionSettingsPayload(tokenCeiling, compactionMode);
    try {
      const saved = await saveAiSettings({
        baseUrl: baseUrl.trim(),
        model: model.trim(),
        apiKey: apiKey.trim() || undefined,
        enrichScans,
        ...budgets,
      });
      setSettings(saved);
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
      if (saved.configured) {
        await runTest();
      } else {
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
      setApiKey('');
      setEnrichScans(reset.enrichScans);
      const budgets = sessionSettingsFromAi(reset);
      setTokenCeiling(budgets.tokenCeiling);
      setCompactionMode(budgets.compactionMode);
      onSaved();
      setNotice('Saved settings removed.');
    } catch (caught) {
      console.error('[fnscope] resetting AI settings failed:', caught);
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setSaving(false);
    }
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
        className="relative flex max-h-[calc(100dvh-1.5rem)] w-full max-w-[470px] flex-col overflow-hidden rounded-lg border border-line-strong bg-surface shadow-2xl"
      >
        <header className="flex shrink-0 items-start justify-between gap-2 border-b border-line px-4 py-3">
          <div className="flex min-w-0 items-start gap-2">
            <span className="mt-0.5 grid h-7 w-7 shrink-0 place-items-center rounded-full bg-accent/15 text-accent">
              <Bot className="h-4 w-4" aria-hidden="true" />
            </span>
            <div className="min-w-0">
              <h2 id="fnscope-ai-settings-title" className="text-[15px] font-medium text-ink">
                AI setup
              </h2>
              <p className="mt-0.5 text-[12px] leading-4 text-muted">
                One provider for the assistant and scan enrichment. Saved locally on this machine.
              </p>
            </div>
          </div>
          <IconButton label="Close AI setup" size="sm" onClick={onClose}>
            <X className="h-3.5 w-3.5" aria-hidden="true" />
          </IconButton>
        </header>

        <div className="min-h-0 flex-1 overflow-y-auto px-4 py-3">
          {loading ? (
            <div className="flex items-center gap-2 py-8 text-[13px] text-muted">
              <Loader2 className="h-4 w-4 animate-spin text-accent" aria-hidden="true" />
              Reading local AI settings…
            </div>
          ) : (
            <form className="space-y-3" onSubmit={(event) => void handleSubmit(event)}>
              <div className="flex flex-wrap items-center gap-1">
                <Badge tone={settings?.configured ? 'ok' : 'warn'}>
                  {settings?.configured ? 'ready' : 'not configured'}
                </Badge>
                <Badge tone="neutral">{SOURCE_LABEL[settings?.source ?? 'defaults']}</Badge>
                {settings?.apiKeySet && settings.apiKeyHint ? (
                  <Badge tone="info">key {settings.apiKeyHint}</Badge>
                ) : null}
              </div>

              <label className="block">
                <span className="mb-1 block text-[12px] font-medium text-ink">API URL</span>
                <input
                  type="url"
                  required
                  value={baseUrl}
                  onChange={(event) => setBaseUrl(event.target.value)}
                  placeholder="https://api.openai.com/v1"
                  spellCheck={false}
                  autoComplete="url"
                  className="h-9 w-full rounded-md border border-line bg-bg px-2.5 font-mono text-[12.5px] text-ink placeholder:text-faint focus-visible:border-accent/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/30"
                />
                <span className="mt-1 block text-[10.5px] leading-4 text-faint">
                  The base URL before <span className="font-mono">/chat/completions</span>.
                  Local examples: <span className="font-mono">http://127.0.0.1:11434/v1</span> (Ollama)
                  or <span className="font-mono">http://127.0.0.1:1234/v1</span> (LM Studio).
                </span>
              </label>

              <label className="block">
                <span className="mb-1 block text-[12px] font-medium text-ink">Model</span>
                <input
                  type="text"
                  required
                  value={model}
                  onChange={(event) => setModel(event.target.value)}
                  placeholder="gpt-4o-mini"
                  spellCheck={false}
                  autoComplete="off"
                  className="h-9 w-full rounded-md border border-line bg-bg px-2.5 font-mono text-[12.5px] text-ink placeholder:text-faint focus-visible:border-accent/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/30"
                />
              </label>

              <label className="block">
                <span className="mb-1 flex items-center justify-between gap-2 text-[12px] font-medium text-ink">
                  <span>API key</span>
                  <span className="font-normal text-faint">
                    {settings?.apiKeySet && settings.apiKeyHint
                      ? `saved ${settings.apiKeyHint}`
                      : 'not saved'}
                  </span>
                </span>
                <span className="relative block">
                  <KeyRound
                    className="pointer-events-none absolute left-2 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-faint"
                    aria-hidden="true"
                  />
                  <input
                    type={showKey ? 'text' : 'password'}
                    value={apiKey}
                    onChange={(event) => setApiKey(event.target.value)}
                    placeholder={
                      settings?.apiKeySet
                        ? 'Leave blank to keep the saved key'
                        : 'sk-… (not needed for a local endpoint)'
                    }
                    spellCheck={false}
                    autoComplete="new-password"
                    className="h-9 w-full rounded-md border border-line bg-bg pl-7 pr-9 font-mono text-[12.5px] text-ink placeholder:text-faint focus-visible:border-accent/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/30"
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
                <span className="mt-1 block text-[10.5px] leading-4 text-faint">
                  The key is written only to the local config file and is never sent back to the
                  browser. A loopback URL may work without a key.
                </span>
              </label>

              <label className="flex items-start gap-2 rounded-md border border-line bg-bg px-2.5 py-2">
                <input
                  type="checkbox"
                  checked={enrichScans}
                  onChange={(event) => setEnrichScans(event.target.checked)}
                  className="mt-0.5 h-3.5 w-3.5 accent-[rgb(var(--accent))]"
                />
                <span className="text-[12px] leading-4">
                  <span className="font-medium text-ink">Use AI for scan enrichment</span>
                  <span className="mt-0.5 block text-muted">
                    The next <span className="font-mono">fnscope scan</span> or{' '}
                    <span className="font-mono">open</span> fills descriptions and step text
                    automatically when <span className="font-mono">--enrich</span> is absent.
                  </span>
                </span>
              </label>

              <fieldset className="rounded-md border border-line bg-bg px-2.5 py-2">
                <legend className="px-1 text-[12px] font-medium text-ink">Session memory</legend>
                <p className="text-[10.5px] leading-4 text-muted">
                  Prompt budget for this project and how old culture notes compact. Every message
                  stays archived in SQLite.
                </p>
                <div className="mt-2 flex flex-wrap items-center gap-1">
                  <span className="mr-1 font-mono text-[9.5px] uppercase tracking-[0.12em] text-faint">
                    Ceiling
                  </span>
                  {TOKEN_CEILINGS.map((ceiling) => (
                    <button
                      key={ceiling}
                      type="button"
                      aria-pressed={tokenCeiling === ceiling}
                      disabled={busy}
                      onClick={() => setTokenCeiling(ceiling)}
                      title={`Cap the working prompt at ${ceiling.toLocaleString('en-US')} tokens`}
                      className={`rounded border px-2 py-0.5 font-mono text-[10.5px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40 ${
                        tokenCeiling === ceiling
                          ? 'border-accent/40 bg-accent/15 text-accent'
                          : 'border-line bg-panel text-muted hover:border-line-strong hover:text-ink'
                      }`}
                    >
                      {CEILING_LABEL[ceiling]}
                    </button>
                  ))}
                </div>
                <div className="mt-1.5 flex flex-wrap items-center gap-1">
                  <span className="mr-1 font-mono text-[9.5px] uppercase tracking-[0.12em] text-faint">
                    Compaction
                  </span>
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
                      className={`rounded border px-2 py-0.5 text-[10.5px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40 ${
                        compactionMode === mode
                          ? 'border-accent/40 bg-accent/15 text-accent'
                          : 'border-line bg-panel text-muted hover:border-line-strong hover:text-ink'
                      }`}
                    >
                      {MODE_LABEL[mode]}
                    </button>
                  ))}
                </div>
              </fieldset>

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

              <div className="flex flex-wrap items-center gap-2 border-t border-line/70 pt-3">
                <Button type="submit" variant="primary" disabled={busy}>
                  {saving ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
                  ) : testing ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
                  ) : (
                    <PlugZap className="h-3.5 w-3.5" aria-hidden="true" />
                  )}
                  {saving ? 'Saving…' : testing ? 'Testing…' : 'Save & test'}
                </Button>
                <Button
                  type="button"
                  variant="secondary"
                  onClick={() => void handleReset()}
                  disabled={busy}
                  title="Remove the saved browser settings"
                >
                  <RotateCcw className="h-3 w-3" aria-hidden="true" />
                  Reset saved
                </Button>
                <span className="ml-auto text-[10.5px] text-faint">
                  Applies to the assistant immediately.
                </span>
              </div>
            </form>
          )}
        </div>
      </section>
    </div>
  );
}
