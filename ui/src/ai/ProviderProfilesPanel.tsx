/**
 * Reusable provider profile manager rendered inside the AI Settings modal.
 * Flat hairline rows list saved endpoints; the inline editor fills from presets,
 * fetches `/models`, sets a default model and saves through one sticky footer.
 */
import { useEffect, useMemo, useRef, useState } from 'react';
import {
  Check,
  Eye,
  EyeOff,
  Info,
  Loader2,
  Plus,
  RefreshCw,
  Search,
  Trash2,
  X,
} from 'lucide-react';
import Button from '../components/Button';
import {
  activateProviderProfile,
  createProviderProfile,
  deleteProviderProfile,
  fetchProviderProfileModels,
  testAi,
  updateProviderProfile,
} from '../api';
import type { AiSettings, ProviderProfile } from '../types/index';
import {
  AI_HELPER,
  AI_INPUT,
  AI_LABEL,
  AI_PILL_BUTTON,
  SettingsFooter,
  StatusBanners,
  TabIntro,
} from './settingsUi';
import {
  PROVIDER_PRESETS,
  applyProviderPreset,
  emptyProviderDraft,
  findActiveProfile,
  matchedProviderPreset,
  mergeProfileModels,
  profileKeyLabel,
  profileModelView,
  providerDraftDirty,
  providerDraftFromProfile,
  providerDraftPayload,
  providerHostLabel,
  type ProviderDraft,
  type ProviderPreset,
} from './profiles';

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
  const seed = useMemo(
    () => emptyProviderDraft({ baseUrl: settings?.baseUrl, model: settings?.model }),
    [settings?.baseUrl, settings?.model]
  );
  const [selectedId, setSelectedId] = useState<string | null>(() => {
    const active = findActiveProfile(profiles, activeId);
    return active?.id ?? profiles[0]?.id ?? null;
  });
  const [draft, setDraft] = useState<ProviderDraft>(() => {
    const initial = findActiveProfile(profiles, activeId) ?? profiles[0];
    return initial ? providerDraftFromProfile(initial) : seed;
  });
  const [showKey, setShowKey] = useState(false);
  const [customModel, setCustomModel] = useState('');
  const [modelQuery, setModelQuery] = useState('');
  const [showAllModels, setShowAllModels] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [testing, setTesting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const nameInputRef = useRef<HTMLInputElement>(null);

  const selectedProfile = selectedId
    ? profiles.find((entry) => entry.id === selectedId) ?? null
    : null;

  // Keep an ongoing edit in sync when the server reports newer models for it.
  useEffect(() => {
    if (!selectedId) return;
    const match = profiles.find((entry) => entry.id === selectedId);
    if (!match) {
      setSelectedId(null);
      return;
    }
    setDraft((previous) => {
      const nextBaseline = providerDraftFromProfile(match);
      if (providerDraftDirty(previous, nextBaseline)) return previous;
      return nextBaseline;
    });
  }, [profiles, selectedId]);

  const baseline = selectedProfile
    ? providerDraftFromProfile(selectedProfile)
    : seed;
  const dirty = providerDraftDirty(draft, baseline);
  const activeProfile = findActiveProfile(profiles, activeId);
  const matchedPreset = matchedProviderPreset(draft.baseUrl);
  const modelView = profileModelView(draft.models, modelQuery, showAllModels);
  const canTest =
    Boolean(selectedProfile?.active) &&
    !dirty &&
    Boolean(settings?.configured) &&
    busy === null &&
    !testing;
  const keyPlaceholder = selectedProfile?.apiKeySet && !draft.clearApiKey
    ? `Saved (${selectedProfile.apiKeyHint ?? '\u2022\u2022\u2022\u2022'}) \u2014 leave blank to keep`
    : 'sk-\u2026 (optional for localhost)';

  function clearBanners() {
    setError(null);
    setNotice(null);
  }

  function startNew(preset?: ProviderPreset, focus = false) {
    setSelectedId(null);
    setDraft(preset ? applyProviderPreset(seed, preset) : seed);
    setShowKey(false);
    setCustomModel('');
    setModelQuery('');
    setShowAllModels(false);
    clearBanners();
    if (focus) {
      window.requestAnimationFrame(() => nameInputRef.current?.focus());
    }
  }

  function selectProfile(profile: ProviderProfile) {
    setSelectedId(profile.id);
    setDraft(providerDraftFromProfile(profile));
    setShowKey(false);
    setCustomModel('');
    setModelQuery('');
    setShowAllModels(false);
    clearBanners();
  }

  function applyPreset(preset: ProviderPreset | null) {
    setDraft((previous) => applyProviderPreset(previous, preset));
    clearBanners();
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
    clearBanners();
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
      setModelQuery('');
      setShowAllModels(false);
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
    clearBanners();
    const payload = {
      ...providerDraftPayload(draft),
      apiKey: draft.apiKey.trim() || undefined,
      models: mergeProfileModels(draft.models, draft.model ? [draft.model] : []),
      activate,
    };
    try {
      const response = selectedProfile
        ? await updateProviderProfile(selectedProfile.id, payload)
        : await createProviderProfile(payload);
      onSettingsChange(response.settings);
      setSelectedId(response.profile.id);
      setDraft(providerDraftFromProfile(response.profile));
      setShowKey(false);
      setCustomModel('');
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

  async function handleTestConnection() {
    if (!canTest) return;
    setTesting(true);
    clearBanners();
    try {
      const result = await testAi();
      if (result.ok) {
        setNotice(`Connected in ${Math.round(result.latencyMs)} ms.`);
      } else {
        setError(result.error || 'The model did not answer.');
      }
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setTesting(false);
    }
  }

  async function handleActivateExisting(profile: ProviderProfile) {
    if (busy) return;
    setBusy(`use:${profile.id}`);
    clearBanners();
    try {
      const next = await activateProviderProfile(profile.id, {
        model: profile.model || undefined,
      });
      onSettingsChange(next);
      const updated = next.profiles?.find((entry) => entry.id === profile.id) ?? profile;
      setSelectedId(updated.id);
      setDraft(providerDraftFromProfile(updated));
      onSaved();
      setNotice(`Switched active provider to ${updated.name}.`);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(null);
    }
  }

  async function handleDelete(profile: ProviderProfile) {
    if (busy) return;
    if (
      !window.confirm(
        `Delete provider profile "${profile.name}"? Any stored key for this profile will be removed.`
      )
    ) {
      return;
    }
    setBusy(`delete:${profile.id}`);
    clearBanners();
    try {
      const next = await deleteProviderProfile(profile.id);
      onSettingsChange(next);
      const remaining = next.profiles ?? [];
      if (selectedId === profile.id) {
        const fallback = findActiveProfile(remaining, next.activeProfileId) ?? remaining[0];
        if (fallback) {
          setSelectedId(fallback.id);
          setDraft(providerDraftFromProfile(fallback));
        } else {
          setSelectedId(null);
          setDraft(emptyProviderDraft({ baseUrl: next.baseUrl, model: next.model }));
        }
      }
      onSaved();
      setNotice(`Deleted ${profile.name}.`);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(null);
    }
  }

  function handleLeftAction() {
    if (selectedProfile) {
      setDraft(providerDraftFromProfile(selectedProfile));
      setShowKey(false);
      setCustomModel('');
      clearBanners();
      return;
    }
    startNew(undefined, false);
  }

  const creating = selectedProfile === null;
  const showNewHeaderButton = profiles.length > 0 || selectedId !== null;

  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col" data-provider-profiles>
      <div className="min-h-0 flex-1 overflow-y-auto p-5">
        <TabIntro
          title="Providers"
          description="Save reusable API endpoints, keys, and fetched model lists."
        />
        <StatusBanners error={error} notice={notice} />

        <section className="border-b border-line pb-4">
          <div className="flex items-center justify-between gap-3">
            <div className="min-w-0">
              <h4 className="text-[13px] font-medium text-ink">Saved profiles</h4>
              <p className={AI_HELPER}>Store endpoints, keys and model lists and switch anytime.</p>
            </div>
            {showNewHeaderButton ? (
              <button
                type="button"
                disabled={busy !== null}
                onClick={() => startNew(undefined, true)}
                className={AI_PILL_BUTTON}
              >
                <Plus className="h-3.5 w-3.5" aria-hidden="true" />
                New profile
              </button>
            ) : null}
          </div>

          {profiles.length > 0 ? (
            <ul className="mt-2 divide-y divide-line/70">
              {profiles.map((profile) => {
                const selected = profile.id === selectedId;
                return (
                  <li
                    key={profile.id}
                    className={`flex flex-wrap items-center gap-x-3 gap-y-1.5 py-2.5 ${
                      selected ? 'bg-active/25' : ''
                    }`}
                  >
                    <button
                      type="button"
                      onClick={() => selectProfile(profile)}
                      className="flex min-w-0 flex-1 items-center gap-2 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                      title="Edit this profile"
                    >
                      <span
                        className={`h-1.5 w-1.5 shrink-0 rounded-full ${
                          profile.active ? 'bg-ok' : 'bg-line-strong'
                        }`}
                        aria-label={profile.active ? 'Active profile' : 'Inactive profile'}
                      />
                      <span className="min-w-0 flex-1">
                        <span className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-0.5">
                          <span className="truncate text-[13px] font-medium text-ink">
                            {profile.name}
                          </span>
                          <span className="truncate font-mono text-[11px] text-muted">
                            {providerHostLabel(profile.baseUrl)}
                          </span>
                        </span>
                        <span className="mt-0.5 flex min-w-0 flex-wrap items-center gap-x-3 gap-y-0.5 text-[11px] text-muted">
                          <span className="truncate font-mono text-ink/80">
                            {profile.model || 'no default model'}
                          </span>
                          <span>{profileKeyLabel(profile)}</span>
                          {profile.models.length > 0 ? (
                            <span className="text-faint">
                              {profile.models.length} model{profile.models.length === 1 ? '' : 's'}
                            </span>
                          ) : null}
                        </span>
                      </span>
                    </button>
                    <div className="flex shrink-0 items-center gap-1">
                      {!profile.active ? (
                        <button
                          type="button"
                          disabled={busy !== null}
                          onClick={() => void handleActivateExisting(profile)}
                          className="rounded-md px-2 py-1 text-[11.5px] font-medium text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:opacity-40"
                        >
                          {busy === `use:${profile.id}` ? (
                            <Loader2 className="h-3 w-3 animate-spin" aria-hidden="true" />
                          ) : (
                            'Use'
                          )}
                        </button>
                      ) : (
                        <span className="px-2 py-1 text-[11px] font-medium text-ok">In use</span>
                      )}
                      <button
                        type="button"
                        disabled={busy !== null}
                        onClick={() => selectProfile(profile)}
                        className="rounded-md px-2 py-1 text-[11.5px] font-medium text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:opacity-40"
                      >
                        Edit
                      </button>
                      <button
                        type="button"
                        aria-label={`Delete ${profile.name}`}
                        title="Delete profile"
                        disabled={busy !== null}
                        onClick={() => void handleDelete(profile)}
                        className="grid h-7 w-7 place-items-center rounded-md text-faint transition-colors hover:bg-err/10 hover:text-err focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:opacity-40"
                      >
                        {busy === `delete:${profile.id}` ? (
                          <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
                        ) : (
                          <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                        )}
                      </button>
                    </div>
                  </li>
                );
              })}
            </ul>
          ) : (
            <div className="mt-2 flex flex-wrap items-center gap-2 border-t border-line/70 py-2.5">
              <Info className="h-3.5 w-3.5 shrink-0 text-faint" aria-hidden="true" />
              <p className="min-w-0 flex-1 text-[12px] text-muted">
                No saved provider profiles yet. Currently using active endpoint on{' '}
                <span className="font-mono text-ink">
                  {activeProfile
                    ? providerHostLabel(activeProfile.baseUrl)
                    : providerHostLabel(settings?.baseUrl ?? '')}
                </span>
                .
              </p>
              <button
                type="button"
                disabled={busy !== null}
                onClick={() => startNew(undefined, true)}
                className="text-[12px] font-medium text-muted underline-offset-4 transition-colors hover:text-ink hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:opacity-40"
              >
                Save as profile
              </button>
            </div>
          )}
        </section>

        <section className="pt-4">
          <h4 className="text-[13px] font-medium text-ink">
            {creating ? 'New profile' : `Edit profile`}
          </h4>

          <div className="mt-2.5 flex flex-wrap items-center gap-1.5">
            <span className="mr-1 text-[11.5px] text-muted">Presets:</span>
            {PROVIDER_PRESETS.map((preset) => {
              const matched = matchedPreset?.id === preset.id;
              return (
                <button
                  key={preset.id}
                  type="button"
                  disabled={busy !== null}
                  aria-pressed={matched}
                  onClick={() => applyPreset(preset)}
                  className={`rounded-full border px-2.5 py-1 text-[11.5px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:opacity-40 ${
                    matched
                      ? 'border-accent/50 bg-accent/15 font-medium text-ink'
                      : 'border-line bg-transparent text-muted hover:border-line-strong hover:text-ink'
                  }`}
                >
                  {preset.name}
                </button>
              );
            })}
            <button
              type="button"
              disabled={busy !== null}
              aria-pressed={matchedPreset === null}
              onClick={() => applyPreset(null)}
              className={`rounded-full border px-2.5 py-1 text-[11.5px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:opacity-40 ${
                matchedPreset === null && draft.baseUrl.trim()
                  ? 'border-accent/50 bg-accent/15 font-medium text-ink'
                  : 'border-line bg-transparent text-muted hover:border-line-strong hover:text-ink'
              }`}
            >
              Custom
            </button>
          </div>

          <div className="mt-3 grid gap-3 sm:grid-cols-2">
            <label className="block">
              <span className={AI_LABEL}>Profile name</span>
              <input
                ref={nameInputRef}
                type="text"
                value={draft.name}
                onChange={(event) => setDraft({ ...draft, name: event.target.value })}
                placeholder="OpenAI Work"
                spellCheck={false}
                className={`${AI_INPUT} mt-1 font-sans`}
              />
            </label>
            <label className="block">
              <span className={AI_LABEL}>API base URL</span>
              <input
                type="url"
                value={draft.baseUrl}
                onChange={(event) => setDraft({ ...draft, baseUrl: event.target.value })}
                placeholder="https://api.openai.com/v1"
                spellCheck={false}
                autoComplete="url"
                className={`${AI_INPUT} mt-1`}
              />
            </label>
          </div>

          <div className="mt-3">
            <div className="flex items-center justify-between gap-2">
              <label htmlFor="ai-provider-key" className={AI_LABEL}>
                API key
              </label>
              {selectedProfile?.apiKeySet ? (
                <label className="inline-flex cursor-pointer items-center gap-1.5 text-[11.5px] text-muted">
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
            <span className="relative mt-1 block">
              <input
                id="ai-provider-key"
                type={showKey ? 'text' : 'password'}
                value={draft.apiKey}
                disabled={draft.clearApiKey || busy !== null}
                onChange={(event) => setDraft({ ...draft, apiKey: event.target.value })}
                placeholder={keyPlaceholder}
                spellCheck={false}
                autoComplete="new-password"
                className={`${AI_INPUT} pr-10 disabled:opacity-50`}
              />
              <button
                type="button"
                onClick={() => setShowKey((visible) => !visible)}
                aria-label={showKey ? 'Hide API key' : 'Show API key'}
                title={showKey ? 'Hide API key' : 'Show API key'}
                className="absolute right-1.5 top-1/2 grid h-7 w-7 -translate-y-1/2 place-items-center rounded text-muted hover:bg-panel hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
              >
                {showKey ? (
                  <EyeOff className="h-3.5 w-3.5" aria-hidden="true" />
                ) : (
                  <Eye className="h-3.5 w-3.5" aria-hidden="true" />
                )}
              </button>
            </span>
            <p className={`mt-1.5 ${AI_HELPER}`}>
              Stored locally in ai.json · never sent to the cloud
              {selectedProfile?.apiKeySet && !draft.clearApiKey
                ? ' · blank keeps the saved key'
                : ''}
            </p>
          </div>

          <div className="mt-4 border-t border-line/70 pt-3.5">
            <div className="flex flex-wrap items-start justify-between gap-2">
              <div className="min-w-0">
                <h5 className="text-[13px] font-medium text-ink">Models</h5>
                <p className={AI_HELPER}>
                  Fetch from <code className="font-mono text-[11px]">/models</code> or add IDs
                  manually. Click to set default.
                </p>
              </div>
              <button
                type="button"
                disabled={busy !== null}
                onClick={() => void handleFetchModels()}
                className={AI_PILL_BUTTON}
              >
                {busy === 'fetch' ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
                ) : (
                  <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" />
                )}
                Fetch models
              </button>
            </div>

            <label className="relative mt-3 block">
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
                placeholder="Add model ID (e.g. gpt-4o, qwen2.5-coder)"
                spellCheck={false}
                className={`${AI_INPUT} pr-20`}
              />
              <button
                type="button"
                disabled={!customModel.trim() || busy !== null}
                onClick={addCustomModel}
                className="absolute right-1 top-1/2 inline-flex h-7 -translate-y-1/2 items-center gap-1 rounded px-2.5 text-[11.5px] font-medium text-accent transition-colors hover:bg-accent/10 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40"
              >
                <Plus className="h-3 w-3" aria-hidden="true" />
                Add
              </button>
            </label>

            {draft.models.length > 0 ? (
              <>
                {modelView.searchable ? (
                  <label className="relative mt-2 block">
                    <Search
                      className="pointer-events-none absolute left-2.5 top-1/2 h-3 w-3 -translate-y-1/2 text-faint"
                      aria-hidden="true"
                    />
                    <input
                      type="search"
                      value={modelQuery}
                      onChange={(event) => setModelQuery(event.target.value)}
                      placeholder={`Search ${draft.models.length} models`}
                      aria-label="Search saved models"
                      spellCheck={false}
                      className="h-8 w-full rounded-md border border-line bg-raised pl-8 pr-2.5 font-mono text-[11px] text-ink placeholder:text-faint focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/30"
                    />
                  </label>
                ) : null}
                {modelView.items.length > 0 ? (
                  <div className="mt-2 flex flex-wrap gap-1.5">
                    {modelView.items.map((modelId) => {
                      const chosen = draft.model === modelId;
                      return (
                        <span
                          key={modelId}
                          className={`inline-flex max-w-full items-stretch overflow-hidden rounded-md border font-mono text-[11px] transition-colors ${
                            chosen
                              ? 'border-accent/60 bg-accent/15 text-ink'
                              : 'border-line bg-raised text-muted hover:border-line-strong hover:text-ink'
                          }`}
                        >
                          <button
                            type="button"
                            onClick={() => setDraft({ ...draft, model: modelId })}
                            className="inline-flex min-w-0 items-center gap-1.5 px-2 py-1 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                            title={
                              chosen ? 'Default model for this profile' : `Set ${modelId} as default`
                            }
                          >
                            {chosen ? (
                              <span
                                className="h-1.5 w-1.5 shrink-0 rounded-full bg-accent"
                                aria-label="Default model"
                              />
                            ) : null}
                            <span className="truncate">{modelId}</span>
                          </button>
                          <button
                            type="button"
                            aria-label={`Remove ${modelId}`}
                            onClick={() => removeModel(modelId)}
                            className="grid w-6 shrink-0 place-items-center border-l border-line/70 text-faint transition-colors hover:bg-err/10 hover:text-err focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                          >
                            <X className="h-2.5 w-2.5" aria-hidden="true" />
                          </button>
                        </span>
                      );
                    })}
                  </div>
                ) : (
                  <p className={`mt-2 ${AI_HELPER}`}>No models match this search.</p>
                )}
                <div className="mt-2 flex items-center justify-between gap-2">
                  {modelView.collapsible ? (
                    <button
                      type="button"
                      onClick={() => setShowAllModels((value) => !value)}
                      className="text-[11.5px] font-medium text-muted transition-colors hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                    >
                      {showAllModels
                        ? 'Show fewer models'
                        : `Show all ${modelView.total} models`}
                    </button>
                  ) : (
                    <span className="text-[11px] text-faint" />
                  )}
                  {modelView.hidden > 0 ? (
                    <span className="text-[11px] text-faint">
                      {modelView.hidden} more · keep typing to narrow
                    </span>
                  ) : null}
                </div>
              </>
            ) : (
              <p className={`mt-2 ${AI_HELPER}`}>No models saved on this profile yet.</p>
            )}
          </div>
        </section>
      </div>

      <SettingsFooter
        leftLabel={creating ? 'Cancel' : 'Revert changes'}
        onLeft={handleLeftAction}
        leftDisabled={creating && !dirty}
        dirty={dirty}
        busy={busy !== null || testing}
      >
        <Button
          type="button"
          variant="secondary"
          size="sm"
          disabled={!canTest}
          title={
            !selectedProfile?.active
              ? 'Save and use this profile before testing; the server tests the active endpoint.'
              : dirty
                ? 'Save or revert your edits before testing.'
                : !settings?.configured
                  ? 'Configure a model and key first.'
                  : 'Test the active endpoint'
          }
          onClick={() => void handleTestConnection()}
        >
          {testing ? (
            <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
          ) : null}
          Test connection
        </Button>
        <Button
          type="button"
          variant="secondary"
          size="sm"
          disabled={busy !== null || testing}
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
          disabled={busy !== null || testing}
          onClick={() => void handleSave(true)}
        >
          {busy === 'activate' ? (
            <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
          ) : (
            <Check className="h-3.5 w-3.5" aria-hidden="true" />
          )}
          Save &amp; Use
        </Button>
      </SettingsFooter>
    </div>
  );
}
