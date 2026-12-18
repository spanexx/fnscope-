import React, { useMemo, useState } from 'react';
import { Check, ChevronRight, Search } from 'lucide-react';
import type { AgentModelOption } from '../lib/types';
import { engineDisplayName, normalizeThinking, thinkingOptions } from '../assistant/session';
import {
  filterModels,
  groupModels,
  isExternalEngine,
  modelOptionLabel,
  modelSourceOf,
  readRecentModels,
  recordRecentModel,
  selectionForModel,
  sourceModelsFor,
  variantLabel,
  writeRecentModels,
  type ModelChoice,
} from './models';

export interface ModelBrowserProps {
  /** Full catalog from GET /api/agent/catalog. */
  models: AgentModelOption[];
  /** Currently saved model id. */
  selectedModel: string;
  /** Currently saved thinking (`default` sentinel or variant token). */
  selectedThinking?: string;
  /** Effective assistant engine; filters OpenCode-native entries for Built-in. */
  engineId?: string | null;
  /** Fires whenever the user picks a model or variant. */
  onChoose: (choice: ModelChoice) => void;
  /** Fires after a complete selection so popovers can close. */
  onDone?: () => void;
  className?: string;
}

/**
 * OpenCode-style model browser: search, Recent + provider groups with Free
 * badges and sublabels, and a right-side variant panel. Shared by the AI
 * Settings modal and the composer popover.
 */
export default function ModelBrowser({
  models,
  selectedModel,
  selectedThinking = 'default',
  engineId = null,
  onChoose,
  onDone,
  className = '',
}: ModelBrowserProps) {
  const available = useMemo(() => sourceModelsFor(models, engineId), [models, engineId]);
  const [query, setQuery] = useState('');
  const [targetId, setTargetId] = useState(selectedModel);
  const [recent, setRecent] = useState<string[]>(() => readRecentModels());

  const external = isExternalEngine(engineId);
  const filtered = useMemo(() => filterModels(available, query), [available, query]);
  const groups = useMemo(() => groupModels(filtered, recent), [filtered, recent]);
  const selectedOption = available.find((option) => option.id === selectedModel);
  const thinkingTarget =
    available.find((option) => option.id === targetId) ?? selectedOption ?? null;
  const variantOptions = thinkingTarget ? thinkingOptions(thinkingTarget.thinking) : [];
  const targetThinking = thinkingTarget
    ? thinkingTarget.id === selectedModel
      ? normalizeThinking(selectedThinking, variantOptions)
      : 'default'
    : 'default';

  function remember(id: string) {
    const next = recordRecentModel(recent, id);
    setRecent(next);
    writeRecentModels(next);
  }

  function rowVariantLabel(option: AgentModelOption): string {
    if (option.id === selectedModel) {
      return variantLabel(normalizeThinking(selectedThinking, thinkingOptions(option.thinking)));
    }
    return variantLabel('default');
  }

  function chooseRow(option: AgentModelOption) {
    remember(option.id);
    setTargetId(option.id);
    const options = thinkingOptions(option.thinking);
    if (options.length > 1) {
      const preferred = option.id === selectedModel ? selectedThinking : 'default';
      onChoose(selectionForModel(option, preferred));
      return;
    }
    onChoose(selectionForModel(option, null));
    onDone?.();
  }

  function chooseVariant(option: AgentModelOption, variant: string) {
    remember(option.id);
    onChoose({
      model: option.id,
      thinking: variant === 'default' ? 'default' : variant,
      source: modelSourceOf(option),
    });
    onDone?.();
  }

  if (external) {
    return (
      <div
        className={`flex h-full items-center justify-center rounded-md border border-line bg-bg/40 px-4 py-5 text-center text-[11.5px] leading-4 text-muted ${className}`}
      >
        {engineDisplayName(engineId)} manages its own model selection. Choose the model inside
        that engine.
      </div>
    );
  }

  return (
    <div
      className={`flex min-h-0 min-w-0 overflow-hidden rounded-md border border-line bg-bg ${className}`}
      data-model-browser
    >
      <div className="flex min-w-0 flex-1 flex-col">
        <label className="relative block shrink-0 border-b border-line/70">
          <Search
            className="pointer-events-none absolute left-2 top-1/2 h-3 w-3 -translate-y-1/2 text-faint"
            aria-hidden="true"
          />
          <input
            type="search"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder="Search models"
            aria-label="Search models"
            spellCheck={false}
            autoComplete="off"
            className="h-8 w-full bg-transparent pl-7 pr-2.5 text-[11.5px] text-ink placeholder:text-faint focus-visible:outline-none"
          />
        </label>
        <div
          role="listbox"
          aria-label="Models"
          className="min-h-0 flex-1 overflow-y-auto p-1"
        >
          {groups.length === 0 ? (
            <p className="px-2 py-3 text-[11px] text-faint">
              {available.length === 0
                ? 'No models reported by the active engine yet.'
                : 'No models match this search.'}
            </p>
          ) : (
            groups.map((group) => (
              <div key={group.id} className="mb-1 last:mb-0">
                <div className="px-2 pb-0.5 pt-1.5 text-[9px] font-semibold uppercase tracking-[0.12em] text-faint">
                  {group.label}
                </div>
                {group.models.map((option) => {
                  const selected = option.id === selectedModel;
                  return (
                    <button
                      key={`${group.id}:${option.id}`}
                      type="button"
                      role="option"
                      aria-selected={selected}
                      onClick={() => chooseRow(option)}
                      onMouseEnter={() => setTargetId(option.id)}
                      onFocus={() => setTargetId(option.id)}
                      className={`flex w-full min-w-0 items-center gap-2 rounded px-2 py-1.5 text-left transition-colors focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50 ${
                        selected ? 'bg-accent/10' : 'hover:bg-raised/70'
                      }`}
                    >
                      <span
                        className={`grid h-3.5 w-3.5 shrink-0 place-items-center rounded-sm border ${
                          selected
                            ? 'border-accent bg-accent text-accent-ink'
                            : 'border-line-strong/70'
                        }`}
                        aria-hidden="true"
                      >
                        {selected ? <Check className="h-2.5 w-2.5" /> : null}
                      </span>
                      <span className="min-w-0 flex-1">
                        <span className="flex min-w-0 items-center gap-1.5">
                          <span className="truncate text-[12px] text-ink">
                            {modelOptionLabel(option, option.id)}
                          </span>
                          {option.free ? (
                            <span className="shrink-0 rounded border border-ok/35 bg-ok/10 px-1 py-px font-mono text-[9px] leading-3 text-ok">
                              Free
                            </span>
                          ) : null}
                        </span>
                        <span className="block truncate font-mono text-[10px] text-faint">
                          {option.id}
                        </span>
                      </span>
                      <span className="flex shrink-0 items-center gap-0.5 text-[10px] text-muted">
                        {rowVariantLabel(option)}
                        <ChevronRight className="h-3 w-3 text-faint" aria-hidden="true" />
                      </span>
                    </button>
                  );
                })}
              </div>
            ))
          )}
        </div>
      </div>
      <div className="flex w-[148px] shrink-0 flex-col border-l border-line bg-panel/40">
        <div className="shrink-0 truncate border-b border-line/70 px-2.5 py-2 font-mono text-[10px] text-faint">
          {thinkingTarget ? modelOptionLabel(thinkingTarget, thinkingTarget.id) : 'Variants'}
        </div>
        <div className="min-h-0 flex-1 space-y-0.5 overflow-y-auto p-1" role="group" aria-label="Thinking">
          {thinkingTarget ? (
            variantOptions.map((variant) => {
              const active = targetThinking === variant;
              return (
                <button
                  key={variant}
                  type="button"
                  aria-pressed={active}
                  onClick={() => chooseVariant(thinkingTarget, variant)}
                  className={`flex w-full items-center justify-between gap-1 rounded px-2 py-1.5 text-left text-[11.5px] transition-colors focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50 ${
                    active
                      ? 'bg-accent/10 font-medium text-ink'
                      : 'text-muted hover:bg-raised/70 hover:text-ink'
                  }`}
                >
                  <span>{variantLabel(variant)}</span>
                  {active ? <Check className="h-3 w-3 text-accent" aria-hidden="true" /> : null}
                </button>
              );
            })
          ) : (
            <p className="px-2 py-2 text-[10.5px] leading-4 text-faint">
              Pick a model to see its thinking variants.
            </p>
          )}
        </div>
      </div>
    </div>
  );
}
