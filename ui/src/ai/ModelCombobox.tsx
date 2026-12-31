/**
 * Single-select searchable model combobox for AI Settings. Replaces the old
 * split-pane browser in the settings modal while keeping one list, one scroll
 * and amber check feedback; the composer keeps ModelBrowser for variants.
 */
import React, { useEffect, useMemo, useRef, useState } from 'react';
import { Check, ChevronDown, Search } from 'lucide-react';
import type { AgentModelOption } from '../types/index';
import { engineDisplayName } from '../assistant/session';
import {
  dedupeModelOptions,
  filterModels,
  isExternalEngine,
  modelComboboxRow,
  modelProviderLabel,
  selectionForModel,
  sourceModelsFor,
  type ModelChoice,
} from './models';

interface ModelComboboxProps {
  models: AgentModelOption[];
  selectedModel: string;
  selectedThinking?: string;
  /** Saved model source hint for a selected id absent from the runtime list. */
  selectedSource?: string;
  engineId?: string | null;
  disabled?: boolean;
  /** Accessible label and empty-selection prompt, e.g. for an inherited watcher model. */
  ariaLabel?: string;
  placeholder?: string;
  onChoose: (choice: ModelChoice) => void;
}

export default function ModelCombobox({
  models,
  selectedModel,
  selectedThinking = 'default',
  selectedSource = '',
  engineId = null,
  disabled = false,
  ariaLabel = 'Active model',
  placeholder = 'No model selected',
  onChoose,
}: ModelComboboxProps) {
  const rootRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const [activeIndex, setActiveIndex] = useState(0);
  const [anchor, setAnchor] = useState<{
    left: number;
    top: number;
    width: number;
    maxHeight: number;
  } | null>(null);

  const external = isExternalEngine(engineId);
  const selectedOpenCode = selectedSource === 'opencode';
  const available = useMemo(() => {
    const listed = dedupeModelOptions(sourceModelsFor(models, engineId));
    const matchIndex = selectedModel
      ? listed.findIndex((option) => option.id === selectedModel)
      : -1;
    if (matchIndex >= 0) {
      if (selectedOpenCode && listed[matchIndex].source !== 'opencode') {
        listed[matchIndex] = { ...listed[matchIndex], source: 'opencode' };
      }
    } else if (selectedModel) {
      const current = models.find((option) => option.id === selectedModel);
      if (current) {
        listed.unshift(selectedOpenCode ? { ...current, source: 'opencode' } : current);
      } else {
        listed.unshift({
          id: selectedModel,
          label: selectedModel,
          provider: selectedOpenCode ? 'OpenCode' : '',
          source: selectedOpenCode ? 'opencode' : 'provider',
          free: false,
          vision: false,
          thinking: [],
        });
      }
    }
    return listed;
  }, [models, engineId, selectedModel, selectedOpenCode]);
  const filtered = useMemo(() => filterModels(available, query), [available, query]);
  const activeRow = activeIndex < filtered.length ? filtered[activeIndex] : filtered[0];
  const selectedOption = available.find((option) => option.id === selectedModel);
  const triggerRow = modelComboboxRow(
    selectedOption ?? {
      id: selectedModel,
      label: selectedModel,
      provider: selectedOpenCode ? 'OpenCode' : '',
      source: selectedOpenCode ? 'opencode' : 'provider',
      free: false,
      vision: false,
      thinking: [],
    }
  );

  useEffect(() => {
    if (!open) return undefined;
    const onPointerDown = (event: PointerEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener('pointerdown', onPointerDown);
    return () => document.removeEventListener('pointerdown', onPointerDown);
  }, [open]);

  useEffect(() => {
    if (!open) return undefined;
    setQuery('');
    setActiveIndex(Math.max(0, available.findIndex((option) => option.id === selectedModel)));
    const place = () => {
      const rect = triggerRef.current?.getBoundingClientRect();
      if (!rect) return;
      const gap = 4;
      const below = window.innerHeight - rect.bottom - gap - 12;
      const above = rect.top - gap - 12;
      const placeAbove = below < 180 && above > below;
      const maxHeight = Math.max(120, Math.min(280, placeAbove ? above : below));
      setAnchor({
        left: rect.left,
        top: placeAbove ? rect.top - gap - maxHeight : rect.bottom + gap,
        width: rect.width,
        maxHeight,
      });
    };
    place();
    window.addEventListener('resize', place);
    window.addEventListener('scroll', place, true);
    const frame = window.requestAnimationFrame(() => searchRef.current?.focus());
    return () => {
      window.cancelAnimationFrame(frame);
      window.removeEventListener('resize', place);
      window.removeEventListener('scroll', place, true);
    };
    // Re-seed only when the popover opens; parent re-renders must not reset typing.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  function choose(option: AgentModelOption) {
    onChoose(selectionForModel(option, option.id === selectedModel ? selectedThinking : null));
    setOpen(false);
  }

  function handleSearchKeyDown(event: React.KeyboardEvent<HTMLInputElement>) {
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      setActiveIndex((index) => Math.min(filtered.length - 1, index + 1));
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      setActiveIndex((index) => Math.max(0, index - 1));
    } else if (event.key === 'Enter') {
      event.preventDefault();
      if (activeRow) choose(activeRow);
    } else if (event.key === 'Escape') {
      event.preventDefault();
      setOpen(false);
    }
  }

  return (
    <div ref={rootRef} className="relative w-full" data-model-combobox>
      <button
        ref={triggerRef}
        type="button"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={ariaLabel}
        disabled={disabled || external || available.length === 0}
        title={
          external
            ? `${engineDisplayName(engineId)} manages its own model selection.`
            : 'Choose the active model'
        }
        onClick={() => setOpen((value) => !value)}
        className="flex h-9 w-full min-w-0 items-center gap-2 rounded-md border border-line bg-raised px-3 text-left transition-colors hover:border-line-strong focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40 disabled:cursor-not-allowed disabled:opacity-50"
      >
        <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-accent" aria-hidden="true" />
        <span className="min-w-0 flex-1 truncate font-mono text-[12px] text-ink">
          {triggerRow.id || placeholder}
        </span>
        <span className="hidden shrink-0 truncate text-[11px] text-faint sm:block">
          {external ? engineDisplayName(engineId) : triggerRow.provider}
        </span>
        <ChevronDown
          className={`h-3.5 w-3.5 shrink-0 text-faint transition-transform ${open ? 'rotate-180' : ''}`}
          aria-hidden="true"
        />
      </button>

      {open && anchor ? (
        <div
          style={{
            position: 'fixed',
            left: anchor.left,
            top: anchor.top,
            width: anchor.width,
            maxHeight: anchor.maxHeight,
            zIndex: 90,
          }}
          className="flex flex-col overflow-hidden rounded-lg border border-line bg-panel shadow-2xl"
        >
          <label className="relative block border-b border-line/70">
            <Search
              className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-faint"
              aria-hidden="true"
            />
            <input
              ref={searchRef}
              type="search"
              value={query}
              onChange={(event) => {
                setQuery(event.target.value);
                setActiveIndex(0);
              }}
              onKeyDown={handleSearchKeyDown}
              placeholder="Search models"
              aria-label="Search models"
              spellCheck={false}
              autoComplete="off"
              className="h-9 w-full bg-transparent pl-8 pr-3 text-[12px] text-ink placeholder:text-faint focus-visible:outline-none"
            />
          </label>
          <div
            role="listbox"
            aria-label="Models"
            className="min-h-0 flex-1 overflow-y-auto overscroll-contain p-1"
          >
            {filtered.length === 0 ? (
              <p className="px-2.5 py-3 text-[11.5px] text-faint">
                {available.length === 0
                  ? 'No models reported by the selected runtime yet.'
                  : 'No models match this search.'}
              </p>
            ) : (
              filtered.map((option, index) => {
                const selected = option.id === selectedModel;
                const row = modelComboboxRow(option);
                return (
                  <button
                    key={row.id}
                    type="button"
                    role="option"
                    aria-selected={selected}
                    onMouseEnter={() => setActiveIndex(index)}
                    onClick={() => choose(option)}
                    className={`flex w-full min-w-0 items-center gap-2 rounded-md px-2.5 py-1.5 text-left transition-colors focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50 ${
                      index === activeIndex ? 'bg-active/60' : ''
                    } ${selected ? 'bg-accent/10' : ''}`}
                  >
                    <span className="min-w-0 flex-1">
                      <span className="block truncate font-mono text-[12px] text-ink">
                        {row.id}
                      </span>
                      {row.secondary ? (
                        <span className="mt-0.5 block truncate text-[11px] text-muted">
                          {row.secondary}
                        </span>
                      ) : null}
                    </span>
                    <span className="shrink-0 truncate text-[10.5px] text-faint">
                      {modelProviderLabel(option)}
                    </span>
                    <span className="grid h-4 w-4 shrink-0 place-items-center">
                      {selected ? (
                        <Check className="h-3.5 w-3.5 text-accent" aria-hidden="true" />
                      ) : null}
                    </span>
                  </button>
                );
              })
            )}
          </div>
        </div>
      ) : null}
    </div>
  );
}
