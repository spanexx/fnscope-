import React, { useEffect, useMemo, useRef, useState } from 'react';
import { Check, Search, Settings } from 'lucide-react';
import type { AgentModelOption, ProviderProfile } from '../types/index';
import { engineDisplayName, normalizeThinking, thinkingOptions } from '../assistant/session';
import {
  REASONING_NOT_ADVERTISED,
  composerModelGroups,
  composerModelRow,
  filterModels,
  isExternalEngine,
  modelSourceOf,
  reasoningIsDefaultOnly,
  runtimeModelOptions,
  selectionForModel,
  stepComposerIndex,
  variantLabel,
  type ModelChoice,
} from './models';
import { composerPickerModels } from './profileModels';
import { findActiveProfile } from './profiles';
import { Segmented } from './settingsUi';

export interface ModelBrowserProps {
  /** Full catalog from GET /api/agent/catalog. */
  models: AgentModelOption[];
  /** Currently saved model id. */
  selectedModel: string;
  /** Currently saved thinking (`default` sentinel or variant token). */
  selectedThinking?: string;
  /** Saved model source (`provider` or `opencode`). */
  modelSource?: string;
  /** Effective assistant engine; filters OpenCode-native entries for Built-in. */
  engineId?: string | null;
  /** Reusable provider profiles shown as flat switcher tabs. */
  profiles?: ProviderProfile[];
  /** Active saved provider profile id. */
  activeProfileId?: string;
  /** Optional FNSCOPE_OPENCODE_MODEL override reported by the server. */
  envModelOverride?: string | null;
  /** Fires whenever the user picks a model or reasoning variant. */
  onChoose: (choice: ModelChoice) => void;
  /** Switches the active provider profile tab. */
  onActivateProfile?: (profileId: string, model?: string) => Promise<void> | void;
  /** Closes the composer popover after a complete selection. */
  onClose?: () => void;
  /** Closes the picker and opens AI Settings, optionally on a specific tab. */
  onOpenSettings?: (tab?: 'model' | 'provider') => void;
  className?: string;
}

/**
 * Single-column composer model picker: flat profile tabs, hairline search,
 * single-select rows and an integrated reasoning footer. Shared through
 * ComposerModelControl by the docked drawer and the Live Operator HUD.
 */
export default function ModelBrowser({
  models,
  selectedModel,
  selectedThinking = 'default',
  modelSource = '',
  engineId = null,
  profiles = [],
  activeProfileId = '',
  envModelOverride = null,
  onChoose,
  onActivateProfile,
  onClose,
  onOpenSettings,
  className = '',
}: ModelBrowserProps) {
  const searchRef = useRef<HTMLInputElement>(null);
  const [query, setQuery] = useState('');
  const [pendingProfileId, setPendingProfileId] = useState<string | null>(null);
  const [runtimeTab, setRuntimeTab] = useState(modelSource === 'opencode');
  const activeProfile = findActiveProfile(profiles, activeProfileId);
  const pendingProfile = pendingProfileId
    ? profiles.find((profile) => profile.id === pendingProfileId) ?? null
    : null;
  const tabProfile = pendingProfile ?? activeProfile;
  const switching = pendingProfileId !== null && pendingProfileId !== activeProfile?.id;
  const runtimeRows = useMemo(
    () =>
      runtimeModelOptions(
        models,
        engineId,
        selectedModel,
        modelSource === 'opencode'
      ),
    [models, engineId, selectedModel, modelSource]
  );
  const showRuntimeTab = profiles.length > 0 && runtimeRows.length > 0;
  const runtimeActive = runtimeTab && showRuntimeTab;

  useEffect(() => {
    setPendingProfileId(null);
  }, [activeProfile?.id]);

  useEffect(() => {
    const frame = window.requestAnimationFrame(() => searchRef.current?.focus());
    return () => window.cancelAnimationFrame(frame);
  }, []);

  const available = useMemo(() => {
    if (runtimeActive) return runtimeRows;
    const isActiveProfile = Boolean(tabProfile && tabProfile.id === activeProfile?.id && !switching);
    const includeSelected =
      !tabProfile || (isActiveProfile && modelSource !== 'opencode');
    return composerPickerModels({
      models,
      engineId,
      profile: tabProfile,
      selectedModel,
      selectedSource: modelSource,
      includeSelected,
      profileActive: isActiveProfile,
    });
  }, [
    runtimeActive,
    runtimeRows,
    models,
    engineId,
    tabProfile,
    activeProfile?.id,
    switching,
    modelSource,
    selectedModel,
  ]);

  const filtered = useMemo(() => filterModels(available, query), [available, query]);
  const groups = useMemo(
    () => composerModelGroups(filtered, runtimeActive ? null : tabProfile?.name ?? null),
    [filtered, runtimeActive, tabProfile?.name]
  );
  const [activeIndex, setActiveIndex] = useState(() =>
    Math.max(0, available.findIndex((option) => option.id === selectedModel))
  );

  useEffect(() => {
    setActiveIndex(0);
  }, [query, tabProfile?.id, runtimeActive]);

  const safeIndex = filtered.length ? Math.min(activeIndex, filtered.length - 1) : -1;
  const highlighted = safeIndex >= 0 ? filtered[safeIndex] : undefined;
  const selectedOption = useMemo(
    () =>
      available.find((option) => option.id === selectedModel) ??
      models.find((option) => option.id === selectedModel),
    [available, models, selectedModel]
  );
  const variantOptions = selectedOption ? thinkingOptions(selectedOption.thinking) : ['default'];
  const normalizedThinking = normalizeThinking(selectedThinking, variantOptions);
  const defaultOnly = reasoningIsDefaultOnly(variantOptions);
  const external = isExternalEngine(engineId);

  function switchProfile(profile: ProviderProfile) {
    if (switching) return;
    if (!runtimeActive && profile.id === tabProfile?.id && !pendingProfileId) return;
    if (!onActivateProfile) return;
    setQuery('');
    setRuntimeTab(false);
    setPendingProfileId(profile.id);
    try {
      const result = onActivateProfile(profile.id, profile.model || undefined);
      if (result && typeof (result as Promise<void>).then === 'function') {
        (result as Promise<void>).catch(() => setPendingProfileId(null));
      }
    } catch {
      setPendingProfileId(null);
    }
  }

  function chooseModel(option: AgentModelOption) {
    if (switching) return;
    const variants = thinkingOptions(option.thinking);
    const preferred = option.id === selectedModel ? selectedThinking : null;
    onChoose(selectionForModel(option, preferred));
    // A model with reasoning choices keeps the popover open for the footer;
    // a model without variants closes cleanly after selection.
    if (variants.length <= 1) onClose?.();
  }

  function chooseVariant(variant: string) {
    if (!selectedModel) return;
    onChoose({
      model: selectedModel,
      thinking: variant === 'default' ? 'default' : variant,
      source: selectedOption
        ? modelSourceOf(selectedOption)
        : modelSource === 'opencode'
          ? 'opencode'
          : 'provider',
    });
  }

  function handleSearchKeyDown(event: React.KeyboardEvent<HTMLInputElement>) {
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      setActiveIndex(stepComposerIndex(safeIndex, 1, filtered.length));
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      setActiveIndex(stepComposerIndex(safeIndex, -1, filtered.length));
    } else if (event.key === 'Enter') {
      event.preventDefault();
      if (highlighted) chooseModel(highlighted);
    } else if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      onClose?.();
    }
  }

  if (external) {
    return (
      <div
        className={`flex min-h-[120px] items-center justify-center px-4 py-5 text-center text-[11.5px] leading-4 text-muted ${className}`}
      >
        {engineDisplayName(engineId)} manages its own model selection. Choose the model inside
        that engine.
      </div>
    );
  }

  return (
    <div
      className={`flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden bg-panel ${className}`}
      data-model-browser
      data-composer-model-picker
    >
      {profiles.length > 0 || onOpenSettings ? (
        <div className="flex shrink-0 items-center gap-1 border-b border-line pr-1">
          {profiles.length > 0 ? (
            <div
              role="tablist"
              aria-label="Provider profiles"
              className="flex min-w-0 flex-1 items-center gap-0.5 overflow-x-auto px-1.5 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
            >
              {profiles.map((profile) => {
                const isActive = !runtimeActive && profile.id === tabProfile?.id;
                return (
                  <button
                    key={profile.id}
                    type="button"
                    role="tab"
                    aria-selected={isActive}
                    disabled={switching && !isActive}
                    onClick={() => switchProfile(profile)}
                    className={`relative inline-flex h-9 shrink-0 items-center gap-1.5 whitespace-nowrap px-2.5 text-[12px] transition-colors focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50 disabled:cursor-wait ${
                      isActive ? 'font-medium text-ink' : 'text-muted hover:text-ink'
                    }`}
                  >
                    {isActive ? (
                      <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-accent" aria-hidden="true" />
                    ) : null}
                    <span>{profile.name}</span>
                    {isActive ? (
                      <span
                        className="absolute inset-x-2.5 bottom-0 h-[2px] rounded-full bg-accent"
                        aria-hidden="true"
                      />
                    ) : null}
                  </button>
                );
              })}
              {showRuntimeTab ? (
                <button
                  type="button"
                  role="tab"
                  aria-selected={runtimeActive}
                  disabled={switching}
                  onClick={() => {
                    setQuery('');
                    setRuntimeTab(true);
                  }}
                  className={`relative inline-flex h-9 shrink-0 items-center gap-1.5 whitespace-nowrap px-2.5 text-[12px] transition-colors focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50 disabled:cursor-wait ${
                    runtimeActive ? 'font-medium text-ink' : 'text-muted hover:text-ink'
                  }`}
                >
                  {runtimeActive ? (
                    <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-accent" aria-hidden="true" />
                  ) : null}
                  <span>OpenCode</span>
                  {runtimeActive ? (
                    <span
                      className="absolute inset-x-2.5 bottom-0 h-[2px] rounded-full bg-accent"
                      aria-hidden="true"
                    />
                  ) : null}
                </button>
              ) : null}
            </div>
          ) : (
            <span className="min-w-0 flex-1 px-3 text-[11px] font-medium text-muted">Models</span>
          )}
          {onOpenSettings ? (
            <button
              type="button"
              aria-label="Open AI Settings"
              title="Open AI Settings"
              onClick={() => onOpenSettings('provider')}
              className="grid h-7 w-7 shrink-0 place-items-center rounded-md text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50"
            >
              <Settings className="h-3.5 w-3.5" aria-hidden="true" />
            </button>
          ) : null}
        </div>
      ) : null}

      <label className="relative block shrink-0 border-b border-line">
        <Search
          className="pointer-events-none absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-faint"
          aria-hidden="true"
        />
        <input
          ref={searchRef}
          type="search"
          role="combobox"
          aria-expanded="true"
          aria-controls="composer-model-listbox"
          aria-activedescendant={highlighted ? `composer-model-${highlighted.id}` : undefined}
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          onKeyDown={handleSearchKeyDown}
          placeholder="Search models..."
          aria-label="Search models"
          spellCheck={false}
          autoComplete="off"
          className="h-10 w-full bg-transparent pl-8 pr-12 text-[12.5px] text-ink placeholder:text-faint [&::-webkit-search-cancel-button]:hidden focus-visible:outline-none"
        />
        <span
          className="pointer-events-none absolute right-3 top-1/2 -translate-y-1/2 text-[10.5px] tabular-nums text-faint"
          aria-label={`${filtered.length} models`}
        >
          {filtered.length}
        </span>
      </label>

      <div
        id="composer-model-listbox"
        role="listbox"
        aria-label="Models"
        className="min-h-0 max-h-[300px] flex-1 overflow-y-auto overflow-x-hidden overscroll-contain p-1 [scrollbar-width:thin] [scrollbar-color:rgb(var(--line))_transparent] [&::-webkit-scrollbar]:w-1.5 [&::-webkit-scrollbar-thumb]:rounded-full [&::-webkit-scrollbar-thumb]:bg-line [&::-webkit-scrollbar-track]:bg-transparent"
      >
        {groups.length === 0 ? (
          <p className="px-2.5 py-4 text-[11.5px] text-muted">
            {available.length === 0
              ? 'No models reported by the active engine yet.'
              : `No models match "${query.trim()}"`}
          </p>
        ) : (
          groups.map((group) => (
            <div key={group.id} className="mb-0.5 last:mb-0">
              <div className="px-2.5 pb-1 pt-2 text-[11px] font-medium text-muted">
                {group.label}
              </div>
              {group.models.map((option) => {
                const index = filtered.findIndex((entry) => entry.id === option.id);
                const selected = option.id === selectedModel;
                const isHighlighted = index === safeIndex;
                const row = composerModelRow(option);
                return (
                  <button
                    key={option.id}
                    id={`composer-model-${option.id}`}
                    type="button"
                    role="option"
                    aria-selected={selected}
                    disabled={switching}
                    onMouseEnter={() => setActiveIndex(index)}
                    onClick={() => chooseModel(option)}
                    className={`flex w-full min-w-0 items-center gap-2 rounded-md px-2.5 py-1.5 text-left transition-colors focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50 disabled:cursor-wait disabled:opacity-60 ${
                      selected
                        ? 'bg-active'
                        : isHighlighted
                          ? 'bg-raised'
                          : 'hover:bg-raised/70'
                    }`}
                  >
                    <span className="min-w-0 flex-1">
                      <span className="flex min-w-0 items-center gap-1.5">
                        <span className="min-w-0 truncate text-[12.5px] font-medium text-ink">
                          {row.title}
                        </span>
                        {row.free ? (
                          <span className="shrink-0 rounded-full bg-ok/10 px-1.5 py-px text-[10px] font-medium leading-4 text-ok">
                            Free
                          </span>
                        ) : null}
                      </span>
                      {row.showId ? (
                        <span
                          className="mt-0.5 block truncate font-mono text-[10.5px] text-faint"
                          onMouseEnter={(event) => {
                            const node = event.currentTarget;
                            // Only offer the raw id tooltip when the line actually overflows.
                            if (node.scrollWidth > node.clientWidth) node.title = row.id;
                            else node.removeAttribute('title');
                          }}
                          onMouseLeave={(event) => event.currentTarget.removeAttribute('title')}
                        >
                          {row.id}
                        </span>
                      ) : null}
                    </span>
                    <span className="grid h-4 w-4 shrink-0 place-items-center" aria-hidden="true">
                      {selected ? <Check className="h-3.5 w-3.5 text-accent" /> : null}
                    </span>
                  </button>
                );
              })}
            </div>
          ))
        )}
      </div>

      {envModelOverride ? (
        <p className="shrink-0 border-t border-line px-3 py-1.5 text-[10.5px] text-muted">
          FNSCOPE_OPENCODE_MODEL forces{' '}
          <span className="font-mono text-ink">{envModelOverride}</span> for OpenCode turns.
        </p>
      ) : null}

      <div className="flex shrink-0 items-center justify-between gap-3 border-t border-line px-3 py-2">
        <span className="text-[11.5px] text-muted">Reasoning</span>
        {defaultOnly ? (
          <span className="inline-flex items-center rounded-full border border-line/70 bg-raised px-2.5 py-1 font-mono text-[11px] text-muted">
            {REASONING_NOT_ADVERTISED}
          </span>
        ) : (
          <Segmented
            ariaLabel="Reasoning"
            semantic="radio"
            value={normalizedThinking}
            onChange={chooseVariant}
            options={variantOptions.map((option) => ({
              value: option,
              label: variantLabel(option),
            }))}
          />
        )}
      </div>
    </div>
  );
}
