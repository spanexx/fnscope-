import React, { useEffect, useRef, useState } from 'react';
import { AlertCircle, FolderOpen, FolderPlus, Loader2, X } from 'lucide-react';
import Badge from '../components/Badge';
import Button from '../components/Button';
import IconButton from '../components/IconButton';
import { createProject, probeEnvironment } from '../api';
import {
  PROJECT_PRESETS,
  applyPreset,
  buildCreatePayload,
  validateBlueprintDraft,
} from '../blueprints/blueprint';
import type { BlueprintDraft, BlueprintErrors, BlueprintField, ProjectPreset } from '../blueprints/blueprint';
import { desktopInvoke, isDesktopShell } from '../platform/desktop';
import type { EnvRuntime } from '../types/index';
import { useFocusTrap } from '../state/useFocusTrap';

interface NewProjectDialogProps {
  open: boolean;
  onClose: () => void;
  /** Receives the registered scope id once the store holds the project. */
  onCreated: (scopeId: string) => void;
  /** Optional stack/assistant prefill; the user still chooses the folder and confirms. */
  initialDraft?: Partial<BlueprintDraft> | null;
}

type DraftField = keyof BlueprintDraft;

const EMPTY_DRAFT: BlueprintDraft = {
  path: '',
  name: '',
  language: '',
  framework: '',
  database: '',
  notes: '',
};

const INPUT_CLASS =
  'h-9 w-full rounded-md border border-line bg-bg px-2.5 font-mono text-[12.5px] text-ink placeholder:text-faint focus-visible:border-accent/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/30 aria-[invalid=true]:border-err/60';

const DATALIST_LANGUAGES = Array.from(new Set(PROJECT_PRESETS.map((preset) => preset.language)));
const DATALIST_FRAMEWORKS = Array.from(new Set(PROJECT_PRESETS.map((preset) => preset.framework)));
const DATALIST_DATABASES = Array.from(new Set(PROJECT_PRESETS.map((preset) => preset.database)));

function errorMessage(error: unknown): string {
  if (error instanceof Error) return error.message;
  return String(error);
}

function isRequiredField(field: DraftField): field is BlueprintField {
  return field === 'path' || field === 'name' || field === 'language';
}

/** Guided blueprint form: the stack is freeform and no runtime is required to save it. */
export default function NewProjectDialog({ open, onClose, onCreated, initialDraft = null }: NewProjectDialogProps) {
  const dialogRef = useRef<HTMLElement>(null);
  const [draft, setDraft] = useState<BlueprintDraft>(EMPTY_DRAFT);
  const [errors, setErrors] = useState<BlueprintErrors>({});
  const [runtimes, setRuntimes] = useState<EnvRuntime[] | null>(null);
  const [probing, setProbing] = useState(false);
  const [probeFailed, setProbeFailed] = useState(false);
  const [saving, setSaving] = useState(false);
  const [browsing, setBrowsing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const desktop = isDesktopShell();
  const busy = saving || browsing;

  const requestClose = () => {
    if (!busy) onClose();
  };

  useFocusTrap(dialogRef, open, requestClose, { initialFocus: true, restoreFocus: true });

  useEffect(() => {
    if (!open) return;
    const controller = new AbortController();
    setDraft({ ...EMPTY_DRAFT, ...(initialDraft ?? {}) });
    setErrors({});
    setError(null);
    setRuntimes(null);
    setProbeFailed(false);
    setProbing(true);
    probeEnvironment(controller.signal)
      .then((loaded) => {
        if (controller.signal.aborted) return;
        setRuntimes(loaded);
      })
      .catch((caught) => {
        if (controller.signal.aborted) return;
        console.error('[fnscope] environment probe failed:', caught);
        setProbeFailed(true);
      })
      .finally(() => {
        if (!controller.signal.aborted) setProbing(false);
      });
    return () => controller.abort();
  }, [open, initialDraft]);

  if (!open) return null;

  const missing = runtimes?.filter((runtime) => !runtime.ready) ?? [];

  function updateField(field: DraftField, value: string) {
    setDraft((current) => ({ ...current, [field]: value }));
    if (isRequiredField(field)) {
      setErrors((current) => ({ ...current, [field]: undefined }));
    }
  }

  function choosePreset(preset: ProjectPreset) {
    if (busy) return;
    setDraft((current) => applyPreset(current, preset));
    setErrors((current) => ({ ...current, language: undefined }));
  }

  async function browse() {
    if (busy) return;
    setBrowsing(true);
    setError(null);
    try {
      const picked = await desktopInvoke<string | null>('pick_folder');
      if (!picked) return;
      const folder = picked.split(/[\\/]/).filter(Boolean).pop() ?? '';
      setDraft((current) => ({
        ...current,
        path: picked,
        name: current.name.trim() ? current.name : folder,
      }));
      setErrors((current) => ({ ...current, path: undefined }));
    } catch (caught) {
      console.error('[fnscope] folder picker failed:', caught);
      setError(errorMessage(caught));
    } finally {
      setBrowsing(false);
    }
  }

  async function handleSubmit(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy) return;
    const found = validateBlueprintDraft(draft);
    setErrors(found);
    setError(null);
    const firstInvalid = (['path', 'name', 'language'] as const).find((field) => found[field]);
    if (firstInvalid) {
      document.getElementById(`fnscope-project-${firstInvalid}`)?.focus();
      return;
    }

    setSaving(true);
    try {
      const created = await createProject(buildCreatePayload(draft));
      onCreated(created.scopeId);
    } catch (caught) {
      console.error('[fnscope] creating project failed:', caught);
      setError(errorMessage(caught));
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="fixed inset-0 z-[70] grid place-items-center p-3 sm:p-6">
      <button
        type="button"
        className="absolute inset-0 bg-black/45"
        aria-label="Close new project"
        onClick={requestClose}
      />
      <section
        id="fnscope-new-project"
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="fnscope-new-project-title"
        className="relative flex max-h-[calc(100dvh-1.5rem)] w-full max-w-[560px] flex-col overflow-hidden rounded-lg border border-line-strong bg-surface shadow-2xl"
      >
        <header className="flex shrink-0 items-start justify-between gap-2 border-b border-line px-4 py-3">
          <div className="flex min-w-0 items-start gap-2">
            <span className="mt-0.5 grid h-7 w-7 shrink-0 place-items-center rounded-full bg-accent/15 text-accent">
              <FolderPlus className="h-4 w-4" aria-hidden="true" />
            </span>
            <div className="min-w-0">
              <h2 id="fnscope-new-project-title" className="text-[15px] font-medium text-ink">
                New project
              </h2>
              <p className="mt-0.5 text-[12px] leading-4 text-muted">
                Stack values are blueprint metadata only. fnscope generates framework-neutral files and never scaffolds an app or installs dependencies.
              </p>
            </div>
          </div>
          <IconButton label="Close new project" size="sm" onClick={requestClose} disabled={busy}>
            <X className="h-3.5 w-3.5" aria-hidden="true" />
          </IconButton>
        </header>

        <div className="min-h-0 flex-1 overflow-y-auto px-4 py-3">
          <form className="space-y-3" noValidate onSubmit={(event) => void handleSubmit(event)}>
            <div role="group" aria-label="Stack presets">
              <span className="mb-1 block text-[12px] font-medium text-ink">Start from a preset</span>
              <div className="grid gap-2 sm:grid-cols-2">
                {PROJECT_PRESETS.map((preset) => {
                  const active =
                    draft.language === preset.language &&
                    draft.framework === preset.framework &&
                    draft.database === preset.database;
                  return (
                    <button
                      key={preset.id}
                      type="button"
                      aria-pressed={active}
                      disabled={busy}
                      onClick={() => choosePreset(preset)}
                      className={`rounded-md border px-2.5 py-2 text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-50 ${
                        active
                          ? 'border-accent/50 bg-accent/10'
                          : 'border-line bg-bg hover:border-line-strong hover:bg-raised'
                      }`}
                    >
                      <span className="block text-[12.5px] font-medium text-ink">{preset.label}</span>
                      <span className="mt-0.5 block font-mono text-[10.5px] leading-4 text-faint">
                        {preset.database}
                      </span>
                    </button>
                  );
                })}
              </div>
            </div>

            <Field
              id="fnscope-project-path"
              label="Folder path"
              error={errors.path}
              hint="An existing folder is reused. A missing folder is created if its parent exists."
            >
              <div className="flex gap-1.5">
                <input
                  id="fnscope-project-path"
                  type="text"
                  value={draft.path}
                  onChange={(event) => updateField('path', event.target.value)}
                  placeholder={desktop ? 'Browse, or type a path' : './demo'}
                  spellCheck={false}
                  autoComplete="off"
                  aria-invalid={Boolean(errors.path)}
                  aria-describedby={errors.path ? 'fnscope-project-path-error' : undefined}
                  className={`${INPUT_CLASS} min-w-0 flex-1`}
                />
                {desktop ? (
                  <Button
                    onClick={() => void browse()}
                    disabled={busy}
                    title="Choose a folder with the system picker"
                  >
                    {browsing ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
                    ) : (
                      <FolderOpen className="h-3.5 w-3.5" aria-hidden="true" />
                    )}
                    Browse
                  </Button>
                ) : null}
              </div>
            </Field>

            <div className="grid gap-3 sm:grid-cols-2">
              <Field id="fnscope-project-name" label="Project name" error={errors.name}>
                <input
                  id="fnscope-project-name"
                  type="text"
                  value={draft.name}
                  onChange={(event) => updateField('name', event.target.value)}
                  placeholder="orders-api"
                  spellCheck={false}
                  autoComplete="off"
                  aria-invalid={Boolean(errors.name)}
                  aria-describedby={errors.name ? 'fnscope-project-name-error' : undefined}
                  className={INPUT_CLASS}
                />
              </Field>
              <Field id="fnscope-project-language" label="Language" error={errors.language}>
                <input
                  id="fnscope-project-language"
                  type="text"
                  list="fnscope-project-languages"
                  value={draft.language}
                  onChange={(event) => updateField('language', event.target.value)}
                  placeholder="TypeScript"
                  spellCheck={false}
                  autoComplete="off"
                  aria-invalid={Boolean(errors.language)}
                  aria-describedby={errors.language ? 'fnscope-project-language-error' : undefined}
                  className={INPUT_CLASS}
                />
              </Field>
            </div>

            <div className="grid gap-3 sm:grid-cols-2">
              <Field id="fnscope-project-framework" label="Framework (optional)">
                <input
                  id="fnscope-project-framework"
                  type="text"
                  list="fnscope-project-frameworks"
                  value={draft.framework ?? ''}
                  onChange={(event) => updateField('framework', event.target.value)}
                  placeholder="NestJS"
                  spellCheck={false}
                  autoComplete="off"
                  className={INPUT_CLASS}
                />
              </Field>
              <Field id="fnscope-project-database" label="Database (optional)">
                <input
                  id="fnscope-project-database"
                  type="text"
                  list="fnscope-project-databases"
                  value={draft.database ?? ''}
                  onChange={(event) => updateField('database', event.target.value)}
                  placeholder="PostgreSQL + Prisma"
                  spellCheck={false}
                  autoComplete="off"
                  className={INPUT_CLASS}
                />
              </Field>
            </div>

            <datalist id="fnscope-project-languages">
              {DATALIST_LANGUAGES.map((value) => (
                <option key={value} value={value} />
              ))}
            </datalist>
            <datalist id="fnscope-project-frameworks">
              {DATALIST_FRAMEWORKS.map((value) => (
                <option key={value} value={value} />
              ))}
            </datalist>
            <datalist id="fnscope-project-databases">
              {DATALIST_DATABASES.map((value) => (
                <option key={value} value={value} />
              ))}
            </datalist>

            <Field id="fnscope-project-notes" label="Architecture notes (optional)">
              <textarea
                id="fnscope-project-notes"
                rows={2}
                value={draft.notes ?? ''}
                onChange={(event) => updateField('notes', event.target.value)}
                placeholder="What this system is for, in a sentence or two"
                spellCheck
                className="w-full resize-y rounded-md border border-line bg-bg px-2.5 py-2 text-[12.5px] leading-5 text-ink placeholder:text-faint focus-visible:border-accent/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/30"
              />
            </Field>

            <div className="rounded-md border border-line bg-bg px-2.5 py-2">
              <div className="mb-1.5 flex items-center justify-between gap-2">
                <span className="text-[12px] font-medium text-ink">Local tools</span>
                <span className="text-[10.5px] text-faint">advice only</span>
              </div>
              {probing ? (
                <span className="flex items-center gap-1.5 text-[12px] text-muted">
                  <Loader2 className="h-3.5 w-3.5 animate-spin text-accent" aria-hidden="true" />
                  Checking PATH…
                </span>
              ) : probeFailed ? (
                <p className="text-[12px] leading-4 text-muted">
                  Could not check local tools. Creating the project still works.
                </p>
              ) : runtimes ? (
                <>
                  <div className="flex flex-wrap gap-1">
                    {runtimes.map((runtime) => (
                      <Badge
                        key={runtime.id}
                        tone={runtime.ready ? 'ok' : 'neutral'}
                        title={runtime.version ?? undefined}
                      >
                        {runtime.label} {runtime.ready ? 'Ready' : 'Not detected'}
                      </Badge>
                    ))}
                  </div>
                  <p className="mt-1.5 text-[11.5px] leading-4 text-muted">
                    {missing.length > 0
                      ? `${missing.map((runtime) => runtime.label).join(', ')} not found on PATH — you can still design your blueprint and install it later.`
                      : 'Every checked tool is on PATH.'}
                  </p>
                </>
              ) : null}
            </div>

            {error ? (
              <div
                role="alert"
                className="flex items-start gap-2 rounded-md border border-err/35 bg-err/10 px-2.5 py-2 text-[12px] leading-5 text-ink"
              >
                <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-err" aria-hidden="true" />
                <span className="whitespace-pre-wrap">{error}</span>
              </div>
            ) : null}

            <div className="flex flex-wrap items-center gap-2 border-t border-line/70 pt-3">
              <Button type="submit" variant="primary" disabled={busy}>
                {saving ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
                ) : (
                  <FolderPlus className="h-3.5 w-3.5" aria-hidden="true" />
                )}
                {saving ? 'Creating…' : 'Create project'}
              </Button>
              <Button type="button" variant="secondary" onClick={requestClose} disabled={busy}>
                Cancel
              </Button>
              <span className="ml-auto text-[10.5px] text-faint">
                Creating never installs or scans code.
              </span>
            </div>
          </form>
        </div>
      </section>
    </div>
  );
}

interface FieldProps {
  id: string;
  label: string;
  error?: string;
  hint?: string;
  children: React.ReactNode;
}

/** Label, control and message kept together so every input stays labelled. */
function Field({ id, label, error, hint, children }: FieldProps) {
  return (
    <div className="block">
      <label htmlFor={id} className="mb-1 block text-[12px] font-medium text-ink">
        {label}
      </label>
      {children}
      {error ? (
        <span id={`${id}-error`} className="mt-1 block text-[11px] leading-4 text-err">
          {error}
        </span>
      ) : hint ? (
        <span className="mt-1 block text-[10.5px] leading-4 text-faint">{hint}</span>
      ) : null}
    </div>
  );
}
