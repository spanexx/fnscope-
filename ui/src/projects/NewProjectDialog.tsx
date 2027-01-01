import React, { useEffect, useRef, useState } from 'react';
import { AlertCircle, FolderOpen, FolderPlus, Loader2, X } from 'lucide-react';
import Button from '../components/Button';
import IconButton from '../components/IconButton';
import { createProject, probeEnvironment } from '../api';
import {
  buildCreatePayload,
  folderNameFromPath,
  validateBlueprintDraft,
  type BlueprintDraft,
  type BlueprintErrors,
  type ProjectPreset,
} from '../blueprints/blueprint';
import { desktopInvoke, isDesktopShell } from '../platform/desktop';
import type { EnvRuntime } from '../types/index';
import { useFocusTrap } from '../state/useFocusTrap';
import BlueprintDetails from './BlueprintDetails';

interface NewProjectDialogProps {
  open: boolean;
  onClose: () => void;
  /** Receives the registered scope id once the store holds the project. */
  onCreated: (scopeId: string) => void;
  /** Optional stack/assistant prefill; the user still chooses the folder and confirms. */
  initialDraft?: Partial<BlueprintDraft> | null;
}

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

function errorMessage(error: unknown): string {
  if (error instanceof Error) return error.message;
  return String(error);
}

/** Folder-first project creation: open/create a folder, then optionally save blueprint metadata. */
export default function NewProjectDialog({
  open,
  onClose,
  onCreated,
  initialDraft = null,
}: NewProjectDialogProps) {
  const dialogRef = useRef<HTMLElement>(null);
  const [draft, setDraft] = useState<BlueprintDraft>(EMPTY_DRAFT);
  const [nameEdited, setNameEdited] = useState(false);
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
    const seeded = { ...EMPTY_DRAFT, ...(initialDraft ?? {}) };
    setDraft(seeded);
    setNameEdited(Boolean(seeded.name.trim() && seeded.name.trim() !== folderNameFromPath(seeded.path)));
    setErrors({});
    setError(null);
    setRuntimes(null);
    setProbeFailed(false);
    setProbing(true);
    probeEnvironment(controller.signal)
      .then((loaded) => {
        if (!controller.signal.aborted) setRuntimes(loaded);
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

  function updateField(field: keyof BlueprintDraft, value: string) {
    if (field === 'path') {
      setDraft((current) => ({
        ...current,
        path: value,
        name: nameEdited ? current.name : folderNameFromPath(value),
      }));
      setErrors((current) => ({ ...current, path: undefined }));
      return;
    }
    if (field === 'name') setNameEdited(true);
    setDraft((current) => ({ ...current, [field]: value }));
    if (field === 'name') setErrors((current) => ({ ...current, name: undefined }));
  }

  function choosePreset(preset: ProjectPreset) {
    if (busy) return;
    setDraft((current) => ({
      ...current,
      language: preset.language,
      framework: preset.framework,
      database: preset.database,
    }));
  }

  async function browse() {
    if (busy) return;
    setBrowsing(true);
    setError(null);
    try {
      const picked = await desktopInvoke<string | null>('pick_folder');
      if (!picked) return;
      const folder = folderNameFromPath(picked);
      setDraft((current) => ({
        ...current,
        path: picked,
        name: nameEdited ? current.name : folder,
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
    const firstInvalid = (['path', 'name'] as const).find((field) => found[field]);
    if (firstInvalid) {
      document.getElementById(`fnscope-project-${firstInvalid}`)?.focus();
      return;
    }

    setSaving(true);
    try {
      const created = await createProject(buildCreatePayload(draft));
      onCreated(created.scopeId);
    } catch (caught) {
      console.error('[fnscope] opening folder failed:', caught);
      setError(errorMessage(caught));
    } finally {
      setSaving(false);
    }
  }

  const folderLabel = draft.name.trim() || folderNameFromPath(draft.path) || 'New folder';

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
                Choose a folder to use as the workspace. Its files appear immediately; blueprint
                metadata stays optional in SQLite, and fnscope never scaffolds an app or installs dependencies.
              </p>
            </div>
          </div>
          <IconButton label="Close new project" size="sm" onClick={requestClose} disabled={busy}>
            <X className="h-3.5 w-3.5" aria-hidden="true" />
          </IconButton>
        </header>

        <div className="min-h-0 flex-1 overflow-y-auto px-4 py-3">
          <form className="space-y-3" noValidate onSubmit={(event) => void handleSubmit(event)}>
            <div className="block">
              <label htmlFor="fnscope-project-path" className="mb-1 block text-[12px] font-medium text-ink">
                Folder path
              </label>
              <div className="flex gap-1.5">
                <input
                  id="fnscope-project-path"
                  type="text"
                  value={draft.path}
                  onChange={(event) => updateField('path', event.target.value)}
                  placeholder={desktop ? 'Browse, or type a folder path' : './demo'}
                  spellCheck={false}
                  autoComplete="off"
                  autoFocus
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
              {errors.path ? (
                <span id="fnscope-project-path-error" className="mt-1 block text-[11px] leading-4 text-err">
                  {errors.path}
                </span>
              ) : (
                <span className="mt-1 block text-[10.5px] leading-4 text-faint">
                  Existing folders open as-is; a missing folder is created. Its files stay on disk and show up immediately.
                </span>
              )}
            </div>

            <div className="grid gap-3 sm:grid-cols-2">
              <div className="block">
                <label htmlFor="fnscope-project-name" className="mb-1 block text-[12px] font-medium text-ink">
                  Workspace name (derived from folder)
                </label>
                <input
                  id="fnscope-project-name"
                  type="text"
                  value={draft.name}
                  onChange={(event) => updateField('name', event.target.value)}
                  placeholder={folderNameFromPath(draft.path) || 'folder-name'}
                  spellCheck={false}
                  autoComplete="off"
                  aria-invalid={Boolean(errors.name)}
                  aria-describedby={errors.name ? 'fnscope-project-name-error' : undefined}
                  className={INPUT_CLASS}
                />
                {errors.name ? (
                  <span id="fnscope-project-name-error" className="mt-1 block text-[11px] leading-4 text-err">
                    {errors.name}
                  </span>
                ) : null}
              </div>
              <div
                data-project-folder-preview
                className="flex min-w-0 flex-col justify-center rounded-md border border-line bg-bg px-2.5 py-1.5"
              >
                <span className="text-[10.5px] uppercase tracking-[0.12em] text-faint">Opens as</span>
                <span className="truncate font-mono text-[12.5px] text-ink" title={folderLabel}>
                  {folderLabel}
                </span>
              </div>
            </div>

            <BlueprintDetails
              draft={draft}
              errors={errors}
              busy={busy}
              onField={updateField}
              onPreset={choosePreset}
              probing={probing}
              probeFailed={probeFailed}
              runtimes={runtimes}
            />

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
                  <FolderOpen className="h-3.5 w-3.5" aria-hidden="true" />
                )}
                {saving ? 'Opening…' : 'Open folder'}
              </Button>
              <Button type="button" variant="secondary" onClick={requestClose} disabled={busy}>
                Cancel
              </Button>
              <span className="ml-auto text-[10.5px] text-faint">
                Files stay on disk; nothing is scaffolded.
              </span>
            </div>
          </form>
        </div>
      </section>
    </div>
  );
}
