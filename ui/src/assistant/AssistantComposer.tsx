import React, { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import {
  ArrowUp,
  AtSign,
  Folder,
  Send,
  Square,
  X,
} from 'lucide-react';
import { latestArchivedSeq } from './composer';
import { useAssistant } from './AssistantProvider';
import { useToast } from '../components/Toast';
import ComposerModelControl from '../ai/ComposerModelControl';
import {
  currentModelOption,
  isExternalEngine,
  sourceModelsFor,
  type ModelChoice,
} from '../ai/models';
import {
  CONTEXT_REF_LIMIT,
  contextKindLabel,
  contextRefKey,
  filterContextCandidates,
  insertMentionText,
  mentionTriggerAt,
  questionCounterLabel,
  skillCommandName,
  slashTriggerAt,
  stripSlashCommand,
  viewContextLabel,
} from '../lib/contextRefs';
import type { ContextRef } from '../lib/types';
import {
  clampAssistantComposerHeight,
  getUiState,
  setUiState,
} from '../state/uiState';

interface PickerItem {
  key: string;
  group: string;
  label: string;
  detail: string;
  context?: ContextRef;
  command?: string;
  messageSeq?: number;
}

const SLASH_COMMANDS: PickerItem[] = [
  { key: 'cmd:plan', group: 'Commands', label: '/plan', detail: 'Switch to Plan mode', command: 'plan' },
  { key: 'cmd:build', group: 'Commands', label: '/build', detail: 'Switch to Build mode', command: 'build' },
  { key: 'cmd:goal', group: 'Commands', label: '/goal', detail: 'Attach the active project goal', command: 'goal' },
  { key: 'cmd:clear', group: 'Commands', label: '/clear', detail: 'Clear explicit context targets', command: 'clear' },
  {
    key: 'cmd:clear-focus',
    group: 'Commands',
    label: '/clear-focus',
    detail: 'Clear workspace focus and automatic context',
    command: 'clear-focus',
  },
];

type PickerState = { mode: 'mention' | 'slash'; start: number; end: number; query: string };

export interface AssistantComposerProps {
  variant: 'docked' | 'floating';
  value: string;
  onChange: (value: string) => void;
  onSubmit: () => void;
  placeholder: string;
  ariaLabel: string;
  textareaRef?: React.RefObject<HTMLTextAreaElement>;
  /** Reply chip / ticker rows rendered above the textarea inside the card. */
  header?: React.ReactNode;
  /** Model picker, mode/access, or floating quick controls on the left. */
  leading?: React.ReactNode;
  /** Camera, mic, voice and other action icons before send. */
  trailing?: React.ReactNode;
  disabled?: boolean;
  sendLabel?: string;
  sendIcon?: 'arrow' | 'send';
  /** Accessible name for the composer form; defaults to the docked assistant label. */
  formLabel?: string;
  /** Closes the model picker and opens AI Settings, optionally on a specific tab. */
  onOpenSettings?: (tab?: 'model' | 'provider') => void;
  /** Reports human composer focus so presence-aware watcher countdowns pause. */
  onFocus?: () => void;
}

/** Shared clean composer card for the Assistant drawer and Live Operator HUD. */
export default function AssistantComposer({
  variant,
  value,
  onChange,
  onSubmit,
  placeholder,
  ariaLabel,
  textareaRef,
  header,
  leading,
  trailing,
  disabled = false,
  sendLabel = 'Send question',
  sendIcon = 'arrow',
  formLabel = 'Assistant composer',
  onOpenSettings,
  onFocus,
}: AssistantComposerProps) {
  const assistant = useAssistant();
  const { push } = useToast();
  const {
    scope,
    configured,
    busy,
    contextRefs,
    autoContextRef,
    contextCandidates,
    focusCandidates,
    addContextRef,
    removeContextRef,
    dismissAutoContext,
    focusContextRef,
    runSlashCommand,
    turns,
    aiSettings,
    agentRuntime,
    catalog,
    saveModelChoice,
    activateProfile,
  } = assistant;
  const internalRef = useRef<HTMLTextAreaElement>(null);
  const formRef = useRef<HTMLFormElement>(null);
  const fieldRef = textareaRef ?? internalRef;
  const [picker, setPicker] = useState<PickerState | null>(null);
  const [modelMenuOpen, setModelMenuOpen] = useState(false);
  const [pickerBox, setPickerBox] = useState<{
    left: number;
    width: number;
    top?: number;
    bottom?: number;
    maxHeight: number;
  } | null>(null);
  const [activeIndex, setActiveIndex] = useState(0);
  const [manualHeight, setManualHeight] = useState<number>(() => {
    const state = getUiState();
    return variant === 'floating'
      ? state.liveOperatorComposerHeight
      : state.assistantComposerHeight;
  });
  const tokenRefs = useRef<Map<string, string>>(new Map());
  const latestSeq = latestArchivedSeq(turns);
  const currentModelId = aiSettings?.model ?? catalog?.current.model ?? '';
  const selectedModelOption = currentModelOption(catalog?.models, currentModelId);
  const effectiveModelEngine = aiSettings?.agentRuntime ?? agentRuntime ?? 'auto';
  const composerModels = sourceModelsFor(catalog?.models ?? [], effectiveModelEngine);
  const currentThinking = aiSettings?.thinking ?? catalog?.current.thinking ?? '';
  const showModelControls =
    Boolean(aiSettings) &&
    !isExternalEngine(effectiveModelEngine) &&
    Boolean(currentModelId) &&
    (composerModels.length > 0 || Boolean(selectedModelOption));

  const handleModelOpenChange = useCallback(
    (next: boolean) => {
      if (next) setPicker(null);
      setModelMenuOpen(next);
    },
    []
  );

  const handleModelChoose = (choice: ModelChoice) => {
    void saveModelChoice(choice.model, choice.thinking, choice.source).catch((caught) => {
      push(caught instanceof Error ? caught.message : String(caught), 'error');
    });
  };

  const handleActivateProfile = (profileId: string, model?: string) =>
    activateProfile(profileId, model).catch((caught) => {
      push(caught instanceof Error ? caught.message : String(caught), 'error');
      throw caught;
    });

  const handleOpenSettings = (tab?: 'model' | 'provider') => {
    setModelMenuOpen(false);
    setPicker(null);
    onOpenSettings?.(tab);
  };

  const items = useMemo<PickerItem[]>(() => {
    if (!picker) return [];
    if (picker.mode === 'slash') {
      const query = picker.query.trim().toLowerCase();
      const commands = SLASH_COMMANDS.filter(
        (item) =>
          !query ||
          item.command?.toLowerCase().includes(query) ||
          item.label.toLowerCase().includes(query)
      );
      const skillItems: PickerItem[] = contextCandidates
        .filter((candidate) => candidate.kind === 'skill')
        .flatMap((candidate) => {
          const command = skillCommandName(candidate.label, candidate.id);
          const aliases = [
            command,
            command.replace(/-/g, ' '),
            `skill ${command}`,
            `skill ${command.replace(/-/g, ' ')}`,
            candidate.label.toLowerCase(),
            candidate.id.toLowerCase(),
          ];
          const matches =
            !query ||
            aliases.some((alias) => alias.includes(query)) ||
            candidate.label.toLowerCase().includes(query);
          if (!matches) return [];
          return [
            {
              key: `skill:${candidate.id}:${command}`,
              group: 'Skills',
              label: `/${command}`,
              detail: `Skill · ${candidate.detail.replace(/^Skill · /, '')}`,
              command: `skill:${candidate.id}`,
              context: { kind: 'skill', id: candidate.id } as ContextRef,
            },
          ];
        });
      return [...commands, ...skillItems];
    }
    // Clicking @ with an empty query shows only context related to the current
    // focus; typing searches the complete project candidate list.
    const focusFiltered = picker.query.trim() === '' && focusCandidates.length > 0;
    const source = focusFiltered ? focusCandidates : contextCandidates;
    const contexts = filterContextCandidates(source, picker.query).map((candidate) => ({
      key: `${candidate.kind}:${candidate.id}`,
      group: candidate.group,
      label: candidate.label,
      detail: candidate.detail,
      context: { kind: candidate.kind, id: candidate.id } as ContextRef,
    }));
    const query = picker.query.toLowerCase();
    const messageItems: PickerItem[] = [];
    if (
      !focusFiltered &&
      latestSeq != null &&
      (!query || `m${latestSeq}`.includes(query) || 'message'.includes(query))
    ) {
      messageItems.push({
        key: `message:m${latestSeq}`,
        group: 'Messages',
        label: `@m${latestSeq}`,
        detail: 'Reference the latest archived message',
        messageSeq: latestSeq,
      });
    }
    return [...contexts, ...messageItems];
  }, [picker, contextCandidates, focusCandidates, latestSeq]);

  useEffect(() => {
    setActiveIndex(0);
  }, [picker?.mode, picker?.query]);

  useEffect(() => {
    if (!picker) return;
    if (items.length === 0) {
      // Keep the picker visible with its empty-state message; Escape closes it.
    }
  }, [picker, items.length]);

  // The popup teleports to <body> so the floating card's overflow can never clip
  // it; its box is re-measured whenever the trigger or viewport moves.
  useLayoutEffect(() => {
    if (!picker) {
      setPickerBox(null);
      return;
    }
    const place = () => {
      const form = formRef.current;
      if (!form || typeof window === 'undefined') return;
      const rect = form.getBoundingClientRect();
      const margin = 8;
      const width = Math.min(Math.max(rect.width, 280), window.innerWidth - margin * 2);
      const left = Math.min(Math.max(margin, rect.left), window.innerWidth - width - margin);
      const spaceAbove = rect.top - margin * 2 - 8;
      const spaceBelow = window.innerHeight - rect.bottom - margin * 2 - 8;
      const upward = spaceAbove >= 190 || spaceAbove >= spaceBelow;
      const maxHeight = Math.max(140, Math.min(290, Math.floor(upward ? spaceAbove : spaceBelow)));
      setPickerBox(
        upward
          ? { left, width, bottom: window.innerHeight - rect.top + 8, maxHeight }
          : { left, width, top: rect.bottom + 8, maxHeight }
      );
    };
    place();
    window.addEventListener('resize', place);
    window.addEventListener('scroll', place, true);
    return () => {
      window.removeEventListener('resize', place);
      window.removeEventListener('scroll', place, true);
    };
  }, [picker, value]);

  // A click outside the composer or its portal picker dismisses the popup, so it
  // cannot linger on top of a modal opened from the workspace.
  useEffect(() => {
    if (!picker) return;
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as Element | null;
      if (!target) return;
      if (formRef.current?.contains(target)) return;
      if (target.closest('[role="listbox"]')) return;
      setPicker(null);
    };
    window.addEventListener('pointerdown', onPointerDown, true);
    return () => window.removeEventListener('pointerdown', onPointerDown, true);
  }, [picker]);

  useLayoutEffect(() => {
    const field = fieldRef.current;
    if (!field) return;
    field.style.height = 'auto';
    const autoMax = variant === 'floating' ? 320 : 240;
    const autoHeight = Math.min(Math.max(field.scrollHeight, 44), autoMax);
    const height = manualHeight > 0 ? manualHeight : autoHeight;
    field.style.height = `${Math.max(44, height)}px`;
    const max = manualHeight > 0 ? manualHeight : autoMax;
    field.style.overflowY = field.scrollHeight > max ? 'auto' : 'hidden';
  }, [value, manualHeight, variant, fieldRef]);

  const updateTrigger = (next: string, caret: number) => {
    const mention = mentionTriggerAt(next, caret);
    if (mention) {
      setModelMenuOpen(false);
      setPicker({ mode: 'mention', start: mention.start, end: mention.end, query: mention.query });
      return;
    }
    const slash = slashTriggerAt(next, caret);
    if (slash) {
      setModelMenuOpen(false);
      setPicker({ mode: 'slash', start: slash.start, end: slash.end, query: slash.query });
      return;
    }
    setPicker(null);
  };

  const handleChange = (event: React.ChangeEvent<HTMLTextAreaElement>) => {
    const next = event.target.value;
    onChange(next);
    if (tokenRefs.current.size) {
      for (const [key, token] of [...tokenRefs.current.entries()]) {
        if (!next.includes(token)) {
          tokenRefs.current.delete(key);
          removeContextRef(key);
        }
      }
    }
    updateTrigger(next, event.target.selectionStart ?? next.length);
  };

  const focusTextareaAt = (caret: number) => {
    window.requestAnimationFrame(() => {
      const field = fieldRef.current;
      if (!field) return;
      field.focus();
      try {
        field.setSelectionRange(caret, caret);
      } catch {
        // A non-focused or hidden field can reject selection; focus still works.
      }
    });
  };

  const openMentionPickerFromButton = () => {
    if (disabled) return;
    const field = fieldRef.current;
    const caret = field?.selectionStart ?? value.length;
    const next = `${value.slice(0, caret)}@${value.slice(caret)}`;
    onChange(next);
    setModelMenuOpen(false);
    setPicker({ mode: 'mention', start: caret, end: caret + 1, query: '' });
    focusTextareaAt(caret + 1);
  };

  const removeChip = (ref: ContextRef) => {
    const key = contextRefKey(ref);
    tokenRefs.current.delete(key);
    removeContextRef(key);
  };

  const selectItem = (item: PickerItem) => {
    if (!picker) return;
    if (item.command && item.context) {
      // A `/skill` row attaches that exact skill without touching canvas focus.
      const next = stripSlashCommand(value, picker.start, picker.end);
      onChange(next.value);
      addContextRef(item.context);
      setPicker(null);
      focusTextareaAt(next.caret);
      return;
    }
    if (item.command) {
      const next = stripSlashCommand(value, picker.start, picker.end);
      onChange(next.value);
      setPicker(null);
      runSlashCommand(item.command);
      focusTextareaAt(next.caret);
      return;
    }
    if (item.messageSeq != null) {
      const next = insertMentionText(value, picker.start, picker.end, `m${item.messageSeq}`);
      onChange(next.value);
      setPicker(null);
      focusTextareaAt(next.caret);
      return;
    }
    if (item.context) {
      const label = item.context.kind === 'function' ? item.label.replace(/\(\)$/, '') : item.label;
      const next = insertMentionText(value, picker.start, picker.end, label);
      onChange(next.value);
      const added = addContextRef(item.context);
      if (added) {
        tokenRefs.current.set(contextRefKey(item.context), `@${label}`);
        focusContextRef(item.context);
      }
      setPicker(null);
      focusTextareaAt(next.caret);
    }
  };

  const refLabel = (ref: ContextRef): string => {
    if (ref.kind === 'annotation' && ref.id === 'all') return 'All open';
    const candidate = contextCandidates.find(
      (entry) => entry.kind === ref.kind && entry.id === ref.id
    );
    if (candidate) return candidate.label;
    if (ref.kind === 'project') return scope ? `Project · ${scope.label || scope.id}` : 'Project';
    if (ref.kind === 'view') return viewContextLabel(ref.id);
    return `${contextKindLabel(ref.kind)} ${ref.id}`;
  };

  const autoKey = autoContextRef ? contextRefKey(autoContextRef) : '';
  const showAuto =
    autoContextRef &&
    autoContextRef.kind !== 'project' &&
    autoKey !== '' &&
    !contextRefs.some((entry) => contextRefKey(entry) === autoKey);

  const beginResize = (event: React.PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
    event.stopPropagation();
    const field = fieldRef.current;
    if (!field) return;
    const startY = event.clientY;
    const startHeight = manualHeight > 0 ? manualHeight : field.offsetHeight;
    let next = manualHeight;
    const move = (moveEvent: PointerEvent) => {
      const wanted = startHeight + (startY - moveEvent.clientY);
      next = clampAssistantComposerHeight(wanted);
      setManualHeight(next);
    };
    const finish = () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', finish);
      window.removeEventListener('pointercancel', finish);
      setUiState(
        variant === 'floating'
          ? { liveOperatorComposerHeight: next }
          : { assistantComposerHeight: next }
      );
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', finish);
    window.addEventListener('pointercancel', finish);
  };

  const resetAutoHeight = () => {
    setManualHeight(0);
    setUiState(
      variant === 'floating'
        ? { liveOperatorComposerHeight: 0 }
        : { assistantComposerHeight: 0 }
    );
  };

  const canSend =
    !disabled && configured !== false && value.trim().length > 0;
  const counter = questionCounterLabel(value.length);
  const pickerNode =
    picker && pickerBox && typeof document !== 'undefined'
      ? createPortal(
          <div
            role="listbox"
            aria-label={picker.mode === 'slash' ? 'Slash commands' : 'Mention context'}
            className="overflow-y-auto rounded-xl border border-line-strong bg-surface p-1 shadow-2xl"
            style={{
              position: 'fixed',
              left: pickerBox.left,
              width: pickerBox.width,
              maxHeight: pickerBox.maxHeight,
              // Below Goal workspace (75) and AppModal (90) backdrops so a modal
              // can never have a stale picker floating on top of it.
              zIndex: 70,
              ...(pickerBox.top !== undefined
                ? { top: pickerBox.top }
                : { bottom: pickerBox.bottom }),
            }}
          >
            {items.length === 0 ? (
              <p className="px-2.5 py-2 text-[12px] text-muted">
                {picker.mode === 'slash' ? 'No matching command.' : `No context matches @${picker.query}`}
              </p>
            ) : (
              (() => {
                const groups: string[] = [];
                for (const item of items) if (!groups.includes(item.group)) groups.push(item.group);
                return groups.map((group) => (
                  <div key={group} className="mb-1 last:mb-0">
                    <div className="px-2 py-1 font-mono text-[10px] uppercase tracking-[0.08em] text-faint">
                      {group}
                    </div>
                    {items
                      .map((item, index) => ({ item, index }))
                      .filter(({ item }) => item.group === group)
                      .map(({ item, index }) => (
                        <button
                          key={item.key}
                          type="button"
                          role="option"
                          aria-selected={index === activeIndex}
                          onMouseDown={(event) => event.preventDefault()}
                          onMouseEnter={() => setActiveIndex(index)}
                          onClick={() => selectItem(item)}
                          className={`flex w-full items-baseline gap-2 rounded-lg px-2.5 py-1.5 text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                            index === activeIndex ? 'bg-accent/12 text-ink' : 'text-muted hover:bg-raised'
                          }`}
                        >
                          <span className="min-w-0 truncate text-[12.5px] font-medium text-ink">
                            {item.label}
                          </span>
                          <span className="ml-auto min-w-0 truncate text-[11px] text-faint">
                            {item.detail}
                          </span>
                        </button>
                      ))}
                  </div>
                ));
              })()
            )}
            {picker.mode === 'mention' && picker.query.trim() === '' && focusCandidates.length > 0 ? (
              <div className="mt-1 border-t border-line/60 px-2.5 pb-1 pt-1.5 text-[10.5px] text-faint">
                Filtered to {autoContextRef ? refLabel(autoContextRef) : 'this view'} · type to
                search all context
              </div>
            ) : null}
          </div>,
          document.body
        )
      : null;

  return (
    <>
    <form
      ref={formRef}
      aria-label={formLabel}
      className="relative"
      onSubmit={(event) => {
        event.preventDefault();
        if (picker || modelMenuOpen) return;
        if (canSend) onSubmit();
      }}
    >
      {header ? <div className="mb-1.5">{header}</div> : null}
      <div
        className={`relative rounded-2xl border border-line bg-panel/90 shadow-[0_4px_18px_rgba(0,0,0,0.10)] transition-colors focus-within:border-accent/55 focus-within:shadow-[0_4px_22px_rgba(0,0,0,0.14)] ${
          variant === 'floating' ? 'px-2.5 pb-2 pt-2' : 'px-3 pb-1.5 pt-2'
        }`}
      >
        <div
          role="separator"
          aria-orientation="horizontal"
          aria-label={
            variant === 'floating'
              ? 'Resize Live Operator composer'
              : 'Resize assistant composer'
          }
          title="Drag to resize the composer up or down; double-click for automatic height"
          onPointerDown={beginResize}
          onDoubleClick={resetAutoHeight}
          className="absolute -top-0.5 left-1/2 h-1 w-10 -translate-x-1/2 cursor-ns-resize touch-none rounded-full bg-line-strong/60 opacity-55 transition-colors hover:bg-accent/70 hover:opacity-100"
        />

        {variant === 'docked' || scope ? (
          <div className="mb-1 flex min-w-0 flex-wrap items-center gap-1 text-[10.5px] text-muted">
            {scope ? (
              <span
                className="inline-flex items-center gap-1 truncate font-mono text-[10px] text-faint"
                title={scope.label || scope.id}
              >
                <Folder className="h-3 w-3 shrink-0" aria-hidden="true" />
                {scope.label || scope.id}
              </span>
            ) : null}
            {showAuto && autoContextRef ? (
              <span className="inline-flex max-w-full items-center gap-1 rounded-md border border-line/70 bg-raised/70 px-1.5 py-0.5 text-[10px] text-muted">
                <span className="text-faint">Focus:</span>
                <button
                  type="button"
                  onClick={() => focusContextRef(autoContextRef)}
                  title={`Focus ${refLabel(autoContextRef)}`}
                  className="max-w-[160px] truncate font-medium text-ink hover:text-accent focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50"
                >
                  {refLabel(autoContextRef)}
                </button>
                <button
                  type="button"
                  aria-label={`Clear automatic context ${refLabel(autoContextRef)}`}
                  title="Stop using the current selection automatically"
                  onClick={dismissAutoContext}
                  className="rounded p-0.5 text-faint hover:text-ink focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50"
                >
                  <X className="h-2.5 w-2.5" aria-hidden="true" />
                </button>
              </span>
            ) : null}
            {contextRefs.map((ref) => {
              const key = contextRefKey(ref);
              return (
                <span
                  key={key}
                  className="inline-flex max-w-full items-center gap-1 rounded-md border border-accent/30 bg-accent/10 px-1.5 py-0.5 text-[10px] text-accent"
                >
                  <span className="inline-flex max-w-[220px] min-w-0 items-center gap-1 truncate">
                    <span className="shrink-0 text-accent/65">{contextKindLabel(ref.kind)}</span>
                    <span className="truncate">{refLabel(ref)}</span>
                  </span>
                  <button
                    type="button"
                    aria-label={`Remove context ${refLabel(ref)}`}
                    title={`Remove ${refLabel(ref)}`}
                    onClick={() => removeChip(ref)}
                    className="rounded p-0.5 text-accent/70 hover:text-accent focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50"
                  >
                    <X className="h-2.5 w-2.5" aria-hidden="true" />
                  </button>
                </span>
              );
            })}
            <button
              type="button"
              aria-label="Add context"
              title="Mention context with @"
              disabled={disabled || configured === false}
              onClick={openMentionPickerFromButton}
              className="grid h-5 w-5 shrink-0 place-items-center rounded-md border border-transparent text-muted transition-colors hover:border-line hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:opacity-40"
            >
              <AtSign className="h-3.5 w-3.5" aria-hidden="true" />
            </button>
            <span className="ml-auto font-mono text-[9.5px] text-faint">
              {contextRefs.length > 0 ? `${contextRefs.length}/${CONTEXT_REF_LIMIT}` : ''}
            </span>
          </div>
        ) : null}

        <textarea
          ref={fieldRef}
          value={value}
          onChange={handleChange}
          onFocus={onFocus}
          onKeyDown={(event) => {
            if (event.nativeEvent.isComposing) return;
            if (modelMenuOpen) {
              if (event.key === 'Enter') {
                event.preventDefault();
                return;
              }
            }
            if (picker) {
              if (event.key === 'ArrowDown') {
                event.preventDefault();
                if (items.length) setActiveIndex((index) => (index + 1) % items.length);
                return;
              }
              if (event.key === 'ArrowUp') {
                event.preventDefault();
                if (items.length) setActiveIndex((index) => (index - 1 + items.length) % items.length);
                return;
              }
              if (event.key === 'Enter' || event.key === 'Tab') {
                event.preventDefault();
                if (items.length) selectItem(items[Math.min(activeIndex, items.length - 1)]);
                return;
              }
              if (event.key === 'Escape') {
                event.preventDefault();
                event.stopPropagation();
                setPicker(null);
                return;
              }
            }
            if (event.key === 'Enter' && !event.shiftKey) {
              event.preventDefault();
              if (canSend) onSubmit();
            }
          }}
          rows={1}
          disabled={disabled || configured === false}
          placeholder={placeholder}
          aria-label={ariaLabel}
          aria-expanded={picker ? true : undefined}
          className={`block w-full resize-none bg-transparent px-0 py-0.5 leading-[1.55] text-ink placeholder:text-faint focus-visible:outline-none disabled:opacity-60 ${
            variant === 'floating' ? 'text-[13px]' : 'text-[14.5px]'
          }`}
        />

        <div className="mt-1 flex min-w-0 flex-wrap items-center gap-1.5">
          {showModelControls ? (
            <ComposerModelControl
              open={modelMenuOpen}
              onOpenChange={handleModelOpenChange}
              models={catalog?.models ?? []}
              profiles={aiSettings?.profiles ?? []}
              activeProfileId={aiSettings?.activeProfileId ?? ''}
              selectedModel={currentModelId}
              selectedThinking={currentThinking}
              modelSource={aiSettings?.modelSource ?? catalog?.current.source ?? ''}
              engineId={effectiveModelEngine}
              envModelOverride={aiSettings?.opencodeModelEnvOverride ?? null}
              onChoose={handleModelChoose}
              onActivateProfile={handleActivateProfile}
              onOpenSettings={onOpenSettings ? handleOpenSettings : undefined}
            />
          ) : null}
          {leading}
          <div className="ml-auto flex min-w-0 shrink-0 items-center gap-1">
            {counter ? (
              <span className="mr-1 font-mono text-[10px] tabular-nums text-faint">{counter}</span>
            ) : null}
            {trailing}
            {busy ? (
              <button
                type="button"
                onClick={() => assistant.stop()}
                aria-label="Stop assistant"
                title="Stop the current answer"
                className="grid h-7 w-7 place-items-center rounded-lg border border-line bg-raised text-ink transition-colors hover:border-line-strong focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
              >
                <Square className="h-3 w-3 fill-current" aria-hidden="true" />
              </button>
            ) : null}
            <button
              type="submit"
              disabled={!canSend}
              aria-label={busy ? 'Queue message' : sendLabel}
              title={
                busy
                  ? 'Queue this message for after the current turn · Shift+Enter for newline'
                  : 'Enter to send \u00b7 Shift+Enter for newline'
              }
              className={`grid h-7 w-7 place-items-center rounded-lg border transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed motion-reduce:transition-none ${
                canSend
                  ? 'border-accent/80 bg-accent/90 text-accent-ink shadow-[inset_0_1px_0_rgb(255_255_255/0.12)] hover:bg-accent'
                  : 'border-line bg-raised text-faint disabled:opacity-45'
              }`}
            >
              {sendIcon === 'send' ? (
                <Send className="h-3.5 w-3.5" aria-hidden="true" />
              ) : (
                <ArrowUp className="h-4 w-4" aria-hidden="true" />
              )}
            </button>
          </div>
        </div>

      </div>
    </form>
    {pickerNode}
    </>
  );
}
