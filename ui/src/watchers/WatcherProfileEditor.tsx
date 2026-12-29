import { Check, ChevronDown, Loader2, Trash2 } from 'lucide-react';
import Badge from '../components/Badge';
import Button from '../components/Button';
import ModelCombobox from '../ai/ModelCombobox';
import {
  REASONING_NOT_ADVERTISED,
  variantLabel,
} from '../ai/models';
import {
  AI_HELPER,
  AI_INPUT,
  AI_LABEL,
  AI_TEXTAREA,
  Segmented,
  SettingsFooter,
  Switch,
} from '../ai/settingsUi';
import type { WatcherMode } from './types';
import { WATCHER_MODES, watcherModeLabel } from './rules';
import type { WatcherProfileEditorProps } from './useWatcherProfileEditor';
import { useWatcherProfileEditor } from './useWatcherProfileEditor';
import WatcherToolsField from './WatcherToolsField';

/**
 * Full watcher profile form: schedule, tools, instructions, engine and model.
 * It owns the draft and its validation; the dialog owns selection and list state.
 */
export default function WatcherProfileEditor(props: WatcherProfileEditorProps) {
  const {
    draft,
    updateDraft,
    resetDraft,
    saveProfile,
    deleteProfile,
    engines,
    catalog,
    engineRef,
    engineOpen,
    setEngineOpen,
    creating,
    dirty,
    auditOnly,
    engineChoices,
    selectedEngineChoice,
    modelEngineId,
    inheritedModel,
    inheritedThinking,
    modelThinking,
    reasoningDefaultOnly,
    thinkingValue,
  } = useWatcherProfileEditor(props);
  const { profile, busy } = props;

  return (
    <div
      className="flex min-h-0 min-w-0 flex-1 flex-col"
      data-watcher-profile-editor={profile?.id ?? 'new'}
    >
      <div className="min-h-0 flex-1 overflow-y-auto p-4 sm:p-5">
        <div className="mb-3">
          <h4 className="text-[13px] font-medium text-ink">
            {profile ? `Edit ${profile.name}` : 'New watcher'}
            {profile?.builtin ? (
              <span className="ml-2 rounded border border-line bg-surface px-1.5 py-0.5 text-[10px] uppercase tracking-[0.08em] text-muted">
                built-in
              </span>
            ) : null}
          </h4>
          <p className="mt-0.5 text-[12px] text-muted">
            Read-only rules for this project; profile changes apply wherever it is enabled.
          </p>
        </div>

        <div className="grid gap-3 sm:grid-cols-2">
          <label className="block">
            <span className={AI_LABEL}>Profile name</span>
            <input
              className={`${AI_INPUT} mt-1 font-sans`}
              value={draft.name}
              onChange={(event) => updateDraft({ name: event.target.value })}
              placeholder="Blueprint auditor"
              spellCheck={false}
            />
          </label>
          <div>
            <span className={AI_LABEL}>Mode</span>
            <Segmented<WatcherMode>
              className="mt-1"
              ariaLabel="Watcher mode"
              value={draft.mode}
              disabled={busy !== null}
              onChange={(mode) => updateDraft({ mode })}
              options={WATCHER_MODES.map((mode) => ({
                value: mode,
                label: watcherModeLabel(mode),
              }))}
            />
          </div>
        </div>

        <div className="mt-3 grid gap-3 sm:grid-cols-2">
          <div>
            <span className={AI_LABEL}>Supervisor engine</span>
            <div ref={engineRef} className="relative mt-1">
              <button
                type="button"
                aria-haspopup="listbox"
                aria-expanded={engineOpen}
                aria-label="Supervisor engine"
                disabled={busy !== null}
                onClick={() => setEngineOpen((value) => !value)}
                className="flex h-9 w-full min-w-0 items-center gap-2 rounded-md border border-line bg-raised px-3 text-left transition-colors hover:border-line-strong focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40 disabled:cursor-not-allowed disabled:opacity-50"
              >
                <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-accent" aria-hidden="true" />
                <span className="min-w-0 flex-1 truncate font-mono text-[12px] text-ink">
                  {selectedEngineChoice.label}
                </span>
                <ChevronDown
                  className={`h-3.5 w-3.5 shrink-0 text-faint transition-transform ${
                    engineOpen ? 'rotate-180' : ''
                  }`}
                  aria-hidden="true"
                />
              </button>
              {engineOpen ? (
                <div
                  role="listbox"
                  aria-label="Supervisor engine choices"
                  className="absolute left-0 right-0 top-[calc(100%+4px)] z-30 overflow-hidden rounded-lg border border-line bg-panel p-1 shadow-2xl"
                >
                  {engineChoices.map((choice) => {
                    const selected = choice.id === draft.engineId;
                    return (
                      <button
                        key={choice.id || 'active'}
                        type="button"
                        role="option"
                        aria-selected={selected}
                        disabled={choice.disabled}
                        onClick={() => {
                          if (choice.disabled) return;
                          updateDraft({ engineId: choice.id });
                          setEngineOpen(false);
                        }}
                        className={`flex w-full min-w-0 items-center gap-2 rounded-md px-2.5 py-1.5 text-left transition-colors focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-50 ${
                          selected ? 'bg-accent/10' : 'hover:bg-active/50'
                        }`}
                      >
                        <span className="min-w-0 flex-1">
                          <span className="block truncate font-mono text-[12px] text-ink">
                            {choice.label}
                          </span>
                          <span className="mt-0.5 block truncate text-[10.5px] text-muted">
                            {choice.note}
                          </span>
                        </span>
                        <span className="grid h-4 w-4 shrink-0 place-items-center">
                          {selected ? (
                            <Check className="h-3.5 w-3.5 text-accent" aria-hidden="true" />
                          ) : null}
                        </span>
                      </button>
                    );
                  })}
                </div>
              ) : null}
            </div>
            <p className={`mt-1 ${AI_HELPER}`}>
              {engines
                ? 'Watcher turns stay read-only on the selected engine and fail closed.'
                : 'Reads available engines from the assistant setup.'}
            </p>
          </div>

          <div
            className={`grid grid-cols-2 gap-2.5 transition-opacity ${
              auditOnly ? 'opacity-50' : ''
            }`}
          >
            <label className="block">
              <span className={AI_LABEL}>Countdown</span>
              <span className="relative mt-1 block">
                <input
                  type="number"
                  min={0}
                  disabled={auditOnly || busy !== null}
                  title={
                    auditOnly
                      ? 'Audit only never schedules a follow-up turn'
                      : 'Seconds before an automatic follow-up'
                  }
                  className={`${AI_INPUT} pr-7 disabled:cursor-not-allowed`}
                  value={draft.countdownSeconds}
                  onChange={(event) => updateDraft({ countdownSeconds: event.target.value })}
                />
                <span className="pointer-events-none absolute right-2.5 top-1/2 -translate-y-1/2 font-mono text-[11px] text-faint">
                  s
                </span>
              </span>
            </label>
            <label className="block">
              <span className={AI_LABEL}>Max turns</span>
              <span className="relative mt-1 block">
                <input
                  type="number"
                  min={1}
                  disabled={auditOnly || busy !== null}
                  title={
                    auditOnly
                      ? 'Audit only never schedules a follow-up turn'
                      : 'Hard cap on consecutive automatic turns'
                  }
                  className={`${AI_INPUT} pr-12 disabled:cursor-not-allowed`}
                  value={draft.maxConsecutiveTurns}
                  onChange={(event) =>
                    updateDraft({ maxConsecutiveTurns: event.target.value })
                  }
                />
                <span className="pointer-events-none absolute right-2.5 top-1/2 -translate-y-1/2 font-mono text-[11px] text-faint">
                  turn
                </span>
              </span>
            </label>
          </div>
        </div>

        <div className="mt-3 grid gap-3 sm:grid-cols-2">
          <div>
            <div className="flex items-baseline justify-between gap-2">
              <span className={AI_LABEL}>Watcher model</span>
              {draft.model || draft.thinking ? (
                <button
                  type="button"
                  disabled={busy !== null}
                  onClick={() => updateDraft({ model: '', thinking: '' })}
                  className="rounded px-1.5 py-0.5 text-[11px] font-medium text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:opacity-40"
                >
                  Use assistant model
                </button>
              ) : null}
            </div>
            <div className="mt-1">
              <ModelCombobox
                models={catalog?.models ?? []}
                selectedModel={draft.model}
                selectedThinking={draft.thinking || 'default'}
                engineId={modelEngineId}
                disabled={busy !== null || catalog === null}
                ariaLabel="Watcher model"
                placeholder={catalog === null ? 'Loading models…' : 'Inherit assistant model'}
                onChoose={(choice) =>
                  updateDraft({
                    model: choice.model,
                    thinking: choice.thinking === 'default' ? '' : choice.thinking,
                  })
                }
              />
            </div>
            <p className={`mt-1 ${AI_HELPER}`}>
              {catalog === null
                ? 'Reading the configured provider model catalog.'
                : draft.model
                  ? 'Overrides the assistant model for watcher turns.'
                  : `Uses the assistant model${inheritedModel ? ` (${inheritedModel})` : ''}; pick one to override.`}
            </p>
          </div>

          <div>
            <span className={AI_LABEL}>Watcher reasoning</span>
            <div className="mt-1">
              {reasoningDefaultOnly ? (
                <span className="inline-flex items-center rounded-full border border-line/70 bg-raised px-2.5 py-1 font-mono text-[11px] text-muted">
                  {catalog === null ? 'Loading…' : REASONING_NOT_ADVERTISED}
                </span>
              ) : (
                <Segmented
                  ariaLabel="Watcher reasoning effort"
                  value={thinkingValue}
                  disabled={busy !== null}
                  onChange={(value) =>
                    updateDraft({ thinking: value === 'default' ? '' : value })
                  }
                  options={modelThinking.map((option) => ({
                    value: option,
                    label: variantLabel(option),
                  }))}
                />
              )}
            </div>
            <p className={`mt-1 ${AI_HELPER}`}>
              {draft.thinking
                ? `Override: ${draft.thinking}.`
                : `Default follows the assistant reasoning level${
                    inheritedThinking && inheritedThinking !== 'default'
                      ? ` (${inheritedThinking})`
                      : ''
                  }.`}
            </p>
          </div>
        </div>

        <div className="mt-3 flex flex-wrap items-center gap-2">
          <Switch
            checked={draft.presenceAware}
            disabled={auditOnly || busy !== null}
            onChange={(next) => updateDraft({ presenceAware: next })}
            label="Pause while typing"
          />
          <span
            className={`text-[12px] font-medium text-ink ${auditOnly ? 'opacity-50' : ''}`}
          >
            Pause while typing
          </span>
          <span className={`text-[11.5px] text-muted ${auditOnly ? 'opacity-50' : ''}`}>
            Countdown pauses while you are active
          </span>
        </div>

        <div className="mt-3">
          <div className="flex flex-wrap items-baseline justify-between gap-2">
            <label htmlFor="watcher-profile-instructions" className={AI_LABEL}>
              Standing instructions
            </label>
            <span className="text-[11.5px] text-muted">
              System prompt · survives context compaction
            </span>
          </div>
          <textarea
            id="watcher-profile-instructions"
            className={`${AI_TEXTAREA} mt-1 min-h-[76px] max-h-[160px] leading-5`}
            rows={3}
            value={draft.instructions}
            onChange={(event) => updateDraft({ instructions: event.target.value })}
            onInput={(event) => {
              const element = event.currentTarget;
              element.style.height = 'auto';
              element.style.height = `${Math.min(160, Math.max(76, element.scrollHeight))}px`;
            }}
            placeholder="Audit schema relations and draft edges after every change."
          />
        </div>

        <WatcherToolsField
          allowedTools={draft.allowedTools}
          busy={busy}
          onChange={(allowedTools) => updateDraft({ allowedTools })}
        />
      </div>

      <SettingsFooter
        leftLabel={creating ? 'Cancel' : 'Revert changes'}
        onLeft={resetDraft}
        leftDisabled={creating && !dirty}
        dirty={dirty}
        busy={busy !== null}
      >
        {profile && !profile.builtin ? (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            disabled={busy !== null}
            onClick={() => void deleteProfile()}
          >
            {busy === `delete:${profile.id}` ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
            ) : (
              <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
            )}
            Delete
          </Button>
        ) : null}
        <Button
          type="button"
          variant="primary"
          size="sm"
          disabled={busy !== null}
          onClick={() => void saveProfile()}
        >
          {busy === 'save' ? (
            <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
          ) : (
            <Check className="h-3.5 w-3.5" aria-hidden="true" />
          )}
          {profile ? 'Save watcher' : 'Create watcher'}
        </Button>
      </SettingsFooter>
    </div>
  );
}
