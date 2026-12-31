import React, { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { ChevronDown } from 'lucide-react';
import type { AgentModelOption, ProviderProfile } from '../types/index';
import ModelBrowser from './ModelBrowser';
import {
  composerPopoverLayout,
  composerTriggerText,
  type ComposerPopoverLayout,
  type ModelChoice,
} from './models';
import { composerPickerModels } from './profileModels';
import { findActiveProfile } from './profiles';

export interface ComposerModelControlProps {
  /** Popover visibility is owned by AssistantComposer for @ and / exclusion. */
  open: boolean;
  onOpenChange: (open: boolean) => void;
  models: AgentModelOption[];
  profiles?: ProviderProfile[];
  activeProfileId?: string;
  selectedModel: string;
  selectedThinking?: string;
  modelSource?: string;
  engineId?: string | null;
  envModelOverride?: string | null;
  onChoose: (choice: ModelChoice) => void;
  onActivateProfile?: (profileId: string, model?: string) => Promise<void> | void;
  onOpenSettings?: (tab?: 'model' | 'provider') => void;
}

/**
 * Composer model trigger plus a fixed, opaque single-column popover. Used by
 * AssistantComposer so the docked drawer and Live Operator HUD stay identical.
 */
export default function ComposerModelControl({
  open,
  onOpenChange,
  models,
  profiles = [],
  activeProfileId = '',
  selectedModel,
  selectedThinking = 'default',
  modelSource = '',
  engineId = null,
  envModelOverride = null,
  onChoose,
  onActivateProfile,
  onOpenSettings,
}: ComposerModelControlProps) {
  const triggerRef = useRef<HTMLButtonElement>(null);
  const popoverRef = useRef<HTMLDivElement>(null);
  const [layout, setLayout] = useState<ComposerPopoverLayout | null>(null);
  const activeProfile = findActiveProfile(profiles, activeProfileId);
  const pickerModels = composerPickerModels({
    models,
    engineId,
    profile: activeProfile,
    selectedModel,
    selectedSource: modelSource,
    includeSelected: !activeProfile || modelSource !== 'opencode',
    profileActive: true,
  });
  const selectedOption =
    pickerModels.find((option) => option.id === selectedModel) ??
    models.find((option) => option.id === selectedModel);
  const trigger = composerTriggerText(selectedOption, selectedModel, selectedThinking);

  useLayoutEffect(() => {
    if (!open) {
      setLayout(null);
      return undefined;
    }
    const place = () => {
      const triggerEl = triggerRef.current;
      if (!triggerEl) return;
      const form = triggerEl.closest('form');
      const rect = (form ?? triggerEl).getBoundingClientRect();
      setLayout(
        composerPopoverLayout(
          { left: rect.left, top: rect.top, bottom: rect.bottom, width: rect.width },
          { width: window.innerWidth, height: window.innerHeight }
        )
      );
    };
    place();
    window.addEventListener('resize', place);
    window.addEventListener('scroll', place, true);
    const observer =
      typeof ResizeObserver !== 'undefined' && triggerRef.current?.closest('form')
        ? new ResizeObserver(place)
        : null;
    const form = triggerRef.current?.closest('form');
    if (observer && form) observer.observe(form);
    return () => {
      window.removeEventListener('resize', place);
      window.removeEventListener('scroll', place, true);
      observer?.disconnect();
    };
  }, [open]);

  useEffect(() => {
    if (!open) return undefined;
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as Node | null;
      if (!target) return;
      if (triggerRef.current?.contains(target)) return;
      if (popoverRef.current?.contains(target)) return;
      onOpenChange(false);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') onOpenChange(false);
    };
    document.addEventListener('pointerdown', onPointerDown, true);
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('pointerdown', onPointerDown, true);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, [open, onOpenChange]);

  const close = () => onOpenChange(false);

  return (
    <>
      <button
        ref={triggerRef}
        type="button"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label="Model"
        title={
          envModelOverride
            ? `${selectedModel} \u00b7 FNSCOPE_OPENCODE_MODEL forces ${envModelOverride} for OpenCode turns`
            : selectedModel
        }
        onClick={() => onOpenChange(!open)}
        className="inline-flex h-6 max-w-[180px] min-w-0 shrink-0 items-center gap-1 rounded-full border border-line bg-raised px-2 text-[11px] font-medium text-ink transition-colors hover:border-line-strong hover:bg-active focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
      >
        <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-accent" aria-hidden="true" />
        <span className="truncate">{trigger.title}</span>
        <span className="shrink-0 text-[10px] font-normal text-faint">
          {'\u00b7'} {trigger.reasoning}
        </span>
        <ChevronDown
          className={`h-3 w-3 shrink-0 text-faint transition-transform ${open ? 'rotate-180' : ''}`}
          aria-hidden="true"
        />
      </button>
      {open && layout && typeof document !== 'undefined'
        ? createPortal(
            <div
              ref={popoverRef}
              data-composer-model-popover
              role="dialog"
              aria-label="Choose model"
              style={{
                position: 'fixed',
                left: layout.left,
                width: layout.width,
                maxWidth: 'calc(100vw - 1rem)',
                maxHeight: layout.maxHeight,
                zIndex: 80,
                ...(layout.top !== undefined ? { top: layout.top } : { bottom: layout.bottom }),
              }}
              className="flex flex-col overflow-hidden rounded-xl border border-line bg-panel shadow-2xl"
            >
              <ModelBrowser
                models={models}
                selectedModel={selectedModel}
                selectedThinking={selectedThinking}
                modelSource={modelSource}
                engineId={engineId}
                profiles={profiles}
                activeProfileId={activeProfileId}
                envModelOverride={envModelOverride}
                onChoose={onChoose}
                onActivateProfile={onActivateProfile}
                onClose={close}
                onOpenSettings={onOpenSettings}
              />
            </div>,
            document.body
          )
        : null}
    </>
  );
}
