/**
 * Reusable provider profile manager rendered inside the AI Settings modal.
 * Lets users save multiple OpenAI-compatible endpoints, fetch their `/models`,
 * pick a default model per profile, and activate one with a single click.
 */
import { useEffect, useState } from 'react';
import {
  AlertCircle,
  Check,
  CheckCircle2,
  Eye,
  EyeOff,
  KeyRound,
  Loader2,
  Plus,
  RefreshCw,
  Server,
  Trash2,
  X,
} from 'lucide-react';
import Button from '../components/Button';
import { INPUT, LABEL, SMALL_INPUT } from '../components/formStyles';
import {
  activateProviderProfile,
  createProviderProfile,
  deleteProviderProfile,
  fetchProviderProfileModels,
  updateProviderProfile,
} from '../api';
import type { AiSettings, ProviderProfile } from '../lib/types';
import {
  PROVIDER_PRESETS,
  mergeProfileModels,
  profileKeyLabel,
  providerHostLabel,
  type ProviderPreset,
} from './profiles';

interface ProfileDraft {
  name: string;
  baseUrl: string;
  apiKey: string;
  clearApiKey: boolean;
  model: string;
  models: string[];
}

function emptyDraft(seed?: { baseUrl?: string; model?: string }): ProfileDraft {
  return {
    name: '',
    baseUrl: seed?.baseUrl ?? '',
    apiKey: '',
    clearApiKey: false,
    model: seed?.model ?? '',
    models: seed?.model ? [seed.model] : [],
  };
}

function draftFromProfile(profile: ProviderProfile): ProfileDraft {
  const models = mergeProfileModels(profile.models, profile.model ? [profile.model] : []);
  return {
    name: profile.name,
    baseUrl: profile.baseUrl,
    apiKey: '',
    clearApiKey: false,
    model: profile.model,
    models,
  };
}

interface ProviderProfilesPanelProps {
  settings: AiSettings | null;
  onSettingsChange: (next: AiSettings) => void;
  /** Lets the parent sync the active baseUrl/model and re-fetch catalog. */
  onSaved: () => void;
}

export default function ProviderProfilesPanel({
  settings,
  onSettingsChange,
  onSaved,
}: ProviderProfilesPanelProps) {
  const profiles = settings?.profiles ?? [];
  const activeId = settings?.activeProfileId ?? '';
  const [selectedId, setSelectedId] = useState<string | null>(() => {
    const active = profiles.find((entry) => entry.active || entry.id === activeId);
    return active?.id ?? profiles[0]?.id ?? null;
  });
  const [draft, setDraft] = useState<ProfileDraft>(() => {
    const initial =
      profiles.find((entry) => entry.active || entry.id === activeId) ?? profiles[0];
    return initial
      ? draftFromProfile(initial)
      : emptyDraft({ baseUrl: settings?.baseUrl, model: settings?.model });
  });
  const [showKey, setShowKey] = useState(false);
  const [customModel, setCustomModel] = useState('');
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  // Keep draft synced when a profile finishes loading for the first time.
  useEffect(() => {
    if (!selectedId) return;
    const match = profiles.find((entry) => entry.id === selectedId);
    if (!match) {
      setSelectedId(null);
      return;
    }
    setDraft((previous) => {
      if (previous.baseUrl === match.baseUrl && previous.name === match.name) {
        return {
          ...previous,
          models: mergeProfileModels(previous.models, match.models),
        };
      }
      return previous;
    });
  }, [profiles, selectedId]);

  const selectedProfile = selectedId
    ? profiles.find((entry) => entry.id === selectedId) ?? null
    : null;

  function selectProfile(profile: ProviderProfile) {
    setSelectedId(profile.id);
    setDraft(draftFromProfile(profile));
    setShowKey(false);
    setCustomModel('');
    setError(null);
    setNotice(null);
  }

  function startNew(preset?: ProviderPreset) {
    setSelectedId(null);
    setDraft(
      preset
        ? {
            name: preset.name,
            baseUrl: preset.baseUrl,
            apiKey: '',
            clearApiKey: false,
            model: preset.defaultModel,
            models: preset.defaultModel ? [preset.defaultModel] : [],
          }
        : emptyDraft()
    );
    setShowKey(false);
    setCustomModel('');
    setError(null);
    setNotice(null);
  }

  function addCustomModel() {
    const trimmed = customModel.trim();
    if (!trimmed) return;
    setDraft((previous) => ({
      ...previous,
      model: previous.model || trimmed,
      models: mergeProfileModels(previous.models, [trimmed]),
    }));
    setCustomModel('');
  }

  function removeModel(modelId: string) {
    setDraft((previous) => {
      const nextModels = previous.models.filter((entry) => entry !== modelId);
      const nextSelected =
        previous.model === modelId ? nextModels[0] ?? '' : previous.model;
      return { ...previous, model: nextSelected, models: nextModels };
    });
  }

  async function handleFetchModels() {
    const baseUrl = draft.baseUrl.trim();
    if (!baseUrl) {
      setError('Enter an API base URL before fetching models.');
      return;
    }
    if (busy) return;
    setBusy('fetch');
    setError(null);
    setNotice(null);
    try {
      const result = await fetchProviderProfileModels({
        profileId: selectedProfile?.id,
        baseUrl,
        apiKey: draft.apiKey.trim() || undefined,
      });
      if (!result.ok) {
        setError(result.error || 'Could not fetch models from that endpoint.');
        return;
      }
      const fetchedIds = result.models.map((entry) => entry.id);
      if (fetchedIds.length === 0) {
        setNotice('Endpoint answered, but returned no models.');
        return;
      }
      setDraft((previous) => {
        const merged = mergeProfileModels(previous.models, fetchedIds);
        return {
          ...previous,
          models: merged,
          model: previous.model || fetchedIds[0] || '',
        };
      });
      if (result.profile && settings) {
        const updatedList = (settings.profiles ?? []).map((entry) =>
          entry.id === result.profile?.id ? result.profile : entry
        );
        onSettingsChange({ ...settings, profiles: updatedList });
      }
      setNotice(`Found ${fetchedIds.length} model${fetchedIds.length === 1 ? '' : 's'}.`);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(null);
    }
  }

  async function handleSave(activate: boolean) {
    const name = draft.name.trim();
    const baseUrl = draft.baseUrl.trim();
    if (!name) {
      setError('Profile name is required.');
      return;
    }
    if (!baseUrl) {
      setError('API base URL is required.');
      return;
    }
    if (busy) return;
    setBusy(activate ? 'activate' : 'save');
    setError(null);
    setNotice(null);
    const models = mergeProfileModels(draft.models, draft.model ? [draft.model] : []);
    const payload = {
      name,
      baseUrl,
      apiKey: draft.apiKey.trim() || undefined,
      clearApiKey: draft.clearApiKey,
      model: draft.model.trim(),
      models,
      activate,
    };
    try {
      const response = selectedProfile
        ? await updateProviderProfile(selectedProfile.id, payload)
        : await createProviderProfile(payload);
      onSettingsChange(response.settings);
      setSelectedId(response.profile.id);
      setDraft(draftFromProfile(response.profile));
      setShowKey(false);
      onSaved();
      setNotice(
        activate
          ? `Saved and activated ${response.profile.name}.`
          : `Saved profile ${response.profile.name}.`
      );
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(null);
    }
  }

  async function handleActivateExisting(profile: ProviderProfile) {
    if (busy) return;
    setBusy(`use:${profile.id}`);
    setError(null);
    setNotice(null);
    try {
      const next = await activateProviderProfile(profile.id, {
        model: profile.model || undefined,
      });
      onSettingsChange(next);
      setSelectedId(profile.id);
      setDraft(draftFromProfile(profile));
      onSaved();
      setNotice(`Switched active provider to ${profile.name}.`);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(null);
    }
  }

  async function handleDelete() {
    if (!selectedProfile || busy) return;
    if (
      !window.confirm(
        `Delete provider profile "${selectedProfile.name}"? Any stored key for this profile will be removed.`
      )
    ) {
      return;
    }
    setBusy('delete');
    setError(null);
    setNotice(null);
    try {
      const next = await deleteProviderProfile(selectedProfile.id);
      onSettingsChange(next);
      setSelectedId(null);
      setDraft(emptyDraft());
      onSaved();
      setNotice(`Deleted ${selectedProfile.name}.`);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(null);
    }
  }

  const keyPlaceholder = selectedProfile?.apiKeySet && !draft.clearApiKey
    ? `Saved (${selectedProfile.apiKeyHint ?? '••••'}) — leave blank to keep`
    : 'sk-… (optional for localhost)';

  return (
    <div className="space-y-4" data-provider-profiles>
      {error ? (
        <div
          role="alert"
          className="flex items-start gap-2 rounded-lg border border-err/35 bg-err/10 px-3 py-2 text-[12px] leading-5 text-ink"
        >
          <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-err" aria-hidden="true" />
          <span className="whitespace-pre-wrap">{error}</span>
        </div>
      ) : null}
      {notice ? (
        <div className="flex items-start gap-2 rounded-lg border border-ok/35 bg-ok/10 px-3 py-2 text-[12px] leading-5 text-ink">
          <CheckCircle2 className="mt-0.5 h-3.5 w-3.5 shrink-0 text-ok" aria-hidden="true" />
          <span>{notice}</span>
        </div>
      ) : null}

      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <p className="text-[12.5px] font-medium text-ink">Saved profiles</p>
          <p className="text-[11px] text-muted">
            Store multiple endpoints, keys and model lists and switch anytime.
          </p>
        </div>
        <Button
          type="button"
          size="sm"
          variant="secondary"
          disabled={busy !== null}
          onClick={() => startNew()}
        >
          <Plus className="h-3.5 w-3.5" aria-hidden="true" />
          New profile
        </Button>
      </div>

      {profiles.length > 0 ? (
        <div className="grid gap-2 sm:grid-cols-2">
          {profiles.map((profile) => {
            const selected = profile.id === selectedId;
            return (
              <div
                key={profile.id}
                className={`group flex flex-col gap-2 rounded-lg border p-3 transition-colors ${
                  selected
                    ? 'border-accent/50 bg-accent/5'
                    : 'border-line bg-bg/40 hover:border-line-strong'
                }`}
              >
                <div className="flex items-start gap-2">
                  <button
                    type="button"
                    onClick={() => selectProfile(profile)}
                    className="min-w-0 flex-1 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                  >
                    <div className="flex items-center gap-1.5">
                      <span className="truncate text-[12.5px] font-medium text-ink">
                        {profile.name}
                      </span>
                      {profile.active ? (
                        <span className="shrink-0 rounded-full border border-ok/35 bg-ok/10 px-1.5 py-px font-mono text-[9px] font-medium uppercase tracking-[0.06em] text-ok">
                          Active
                        </span>
                      ) : null}
                    </div>
                    <p className="mt-0.5 truncate font-mono text-[10.5px] text-faint">
                      {providerHostLabel(profile.baseUrl)}
                    </p>
                  </button>
                  {!profile.active ? (
                    <Button
                      type="button"
                      size="sm"
                      variant="ghost"
                      disabled={busy !== null}
                      onClick={() => void handleActivateExisting(profile)}
                      className="shrink-0"
                    >
                      {busy === `use:${profile.id}` ? (
                        <Loader2 className="h-3 w-3 animate-spin" aria-hidden="true" />
                      ) : null}
                      Use
                    </Button>
                  ) : null}
                </div>
                <div className="flex flex-wrap items-center gap-x-3 gap-y-1 border-t border-line/60 pt-2 font-mono text-[10px] text-muted">
                  <span className="inline-flex items-center gap-1">
                    {profile.loopback ? (
                      <Server className="h-3 w-3 text-faint" aria-hidden="true" />
                    ) : (
                      <KeyRound className="h-3 w-3 text-faint" aria-hidden="true" />
                    )}
                    {profileKeyLabel(profile)}
                  </span>
                  <span className="truncate" title={profile.model || 'No model selected'}>
                    {profile.model || 'no model'}
                  </span>
                  {profile.models.length > 0 ? (
                    <span className="ml-auto text-faint">
                      {profile.models.length} model{profile.models.length === 1 ? '' : 's'}
                    </span>
                  ) : null}
                </div>
              </div>
            );
          })}
        </div>
      ) : (
        <div className="rounded-lg border border-dashed border-line-strong bg-bg/30 px-4 py-3 text-[11.5px] leading-5 text-muted">
          No saved provider profiles yet. Pick a preset below or enter your own OpenAI-compatible
          endpoint to save it for one-click switching.
        </div>
      )}

      <div className="space-y-4 rounded-lg border border-line bg-bg/35 p-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <p className="font-mono text-[10px] font-medium uppercase tracking-[0.12em] text-faint">
            {selectedProfile ? `Edit · ${selectedProfile.name}` : 'Create provider profile'}
          </p>
          <div className="flex flex-wrap items-center gap-1">
            {PROVIDER_PRESETS.map((preset) => (
              <button
                key={preset.id}
                type="button"
                disabled={busy !== null}
                onClick={() => startNew(preset)}
                className="rounded-md border border-line bg-surface px-2 py-0.5 text-[10.5px] text-muted transition-colors hover:border-line-strong hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:opacity-40"
              >
                {preset.name}
              </button>
            ))}
          </div>
        </div>

        <div className="grid gap-3 sm:grid-cols-2">
          <label className="block">
            <span className={LABEL}>Profile name</span>
            <input
              type="text"
              value={draft.name}
              onChange={(event) => setDraft({ ...draft, name: event.target.value })}
              placeholder="OpenAI Work"
              spellCheck={false}
              className={INPUT}
            />
          </label>
          <label className="block">
            <span className={LABEL}>API base URL</span>
            <input
              type="url"
              value={draft.baseUrl}
              onChange={(event) => setDraft({ ...draft, baseUrl: event.target.value })}
              placeholder="https://api.openai.com/v1"
              spellCheck={false}
              autoComplete="url"
              className={INPUT}
            />
          </label>
        </div>

        <div className="space-y-1.5">
          <div className="flex items-center justify-between gap-2">
            <span className={LABEL}>API key</span>
            {selectedProfile?.apiKeySet ? (
              <label className="mb-1.5 inline-flex cursor-pointer items-center gap-1.5 text-[10.5px] text-muted">
                <input
                  type="checkbox"
                  checked={draft.clearApiKey}
                  onChange={(event) =>
                    setDraft({ ...draft, clearApiKey: event.target.checked, apiKey: '' })
                  }
                  className="h-3 w-3 accent-accent"
                />
                Remove stored key
              </label>
            ) : null}
          </div>
          <span className="relative block">
            <input
              type={showKey ? 'text' : 'password'}
              value={draft.apiKey}
              disabled={draft.clearApiKey || busy !== null}
              onChange={(event) => setDraft({ ...draft, apiKey: event.target.value })}
              placeholder={keyPlaceholder}
              spellCheck={false}
              autoComplete="new-password"
              className={`${INPUT} pr-9 disabled:opacity-50`}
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
        </div>

        <div className="space-y-2.5 border-t border-line/60 pt-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <p className="text-[12px] font-medium text-ink">Models</p>
              <p className="text-[10.5px] text-muted">
                Fetch from <code className="font-mono text-[10px]">/models</code> or add IDs
                manually, then click one to set the default.
              </p>
            </div>
            <Button
              type="button"
              size="sm"
              variant="secondary"
              disabled={busy !== null}
              onClick={() => void handleFetchModels()}
            >
              {busy === 'fetch' ? (
                <Loader2 className="h-3 w-3 animate-spin" aria-hidden="true" />
              ) : (
                <RefreshCw className="h-3 w-3" aria-hidden="true" />
              )}
              Fetch models
            </Button>
          </div>

          <div className="flex gap-2">
            <input
              type="text"
              value={customModel}
              onChange={(event) => setCustomModel(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === 'Enter') {
                  event.preventDefault();
                  addCustomModel();
                }
              }}
              placeholder="Add model id (e.g. gpt-4o, qwen2.5-coder)"
              spellCheck={false}
              className={`${SMALL_INPUT} flex-1`}
            />
            <Button
              type="button"
              size="sm"
              variant="ghost"
              disabled={!customModel.trim() || busy !== null}
              onClick={addCustomModel}
            >
              Add
            </Button>
          </div>

          {draft.models.length > 0 ? (
            <div className="flex max-h-[140px] flex-wrap gap-1.5 overflow-y-auto rounded-md border border-line bg-bg/60 p-2">
              {draft.models.map((modelId) => {
                const chosen = draft.model === modelId;
                return (
                  <span
                    key={modelId}
                    className={`inline-flex max-w-full items-center gap-1 rounded-md border px-2 py-1 font-mono text-[10.5px] transition-colors ${
                      chosen
                        ? 'border-accent/50 bg-accent/15 text-ink'
                        : 'border-line bg-surface text-muted hover:border-line-strong hover:text-ink'
                    }`}
                  >
                    <button
                      type="button"
                      onClick={() => setDraft({ ...draft, model: modelId })}
                      className="inline-flex min-w-0 items-center gap-1 focus-visible:outline-none"
                      title={chosen ? 'Default model for this profile' : `Set ${modelId} as default`}
                    >
                      {chosen ? (
                        <Check className="h-3 w-3 shrink-0 text-accent" aria-hidden="true" />
                      ) : null}
                      <span className="truncate">{modelId}</span>
                    </button>
                    <button
                      type="button"
                      aria-label={`Remove ${modelId}`}
                      onClick={() => removeModel(modelId)}
                      className="ml-0.5 rounded p-0.5 text-faint hover:bg-raised hover:text-ink"
                    >
                      <X className="h-2.5 w-2.5" aria-hidden="true" />
                    </button>
                  </span>
                );
              })}
            </div>
          ) : (
            <p className="text-[11px] text-faint">No models saved on this profile yet.</p>
          )}
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-line/60 pt-3">
          <div>
            {selectedProfile ? (
              <Button
                type="button"
                variant="danger"
                size="sm"
                disabled={busy !== null}
                onClick={() => void handleDelete()}
              >
                {busy === 'delete' ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
                ) : (
                  <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                )}
                Delete
              </Button>
            ) : null}
          </div>
          <div className="flex items-center gap-2">
            <Button
              type="button"
              variant="secondary"
              size="sm"
              disabled={busy !== null}
              onClick={() => void handleSave(false)}
            >
              {busy === 'save' ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
              ) : null}
              Save profile
            </Button>
            <Button
              type="button"
              variant="primary"
              size="sm"
              disabled={busy !== null}
              onClick={() => void handleSave(true)}
            >
              {busy === 'activate' ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
              ) : (
                <Check className="h-3.5 w-3.5" aria-hidden="true" />
              )}
              Save &amp; Use
            </Button>
          </div>
        </div>
      </div>
    </div>
  );
}
