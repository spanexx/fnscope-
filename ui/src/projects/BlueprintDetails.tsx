import React from 'react';
import { Loader2 } from 'lucide-react';
import Badge from '../components/Badge';
import {
  PROJECT_PRESETS,
  applyPreset,
  type BlueprintDraft,
  type BlueprintErrors,
  type ProjectPreset,
} from '../blueprints/blueprint';
import type { EnvRuntime } from '../types/index';

interface BlueprintDetailsProps {
  draft: BlueprintDraft;
  errors: BlueprintErrors;
  busy: boolean;
  onField: (field: keyof BlueprintDraft, value: string) => void;
  onPreset: (preset: ProjectPreset) => void;
  probing: boolean;
  probeFailed: boolean;
  runtimes: EnvRuntime[] | null;
}

const INPUT_CLASS =
  'h-9 w-full rounded-md border border-line bg-bg px-2.5 font-mono text-[12.5px] text-ink placeholder:text-faint focus-visible:border-accent/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/30 aria-[invalid=true]:border-err/60';

const DATALIST_LANGUAGES = Array.from(new Set(PROJECT_PRESETS.map((preset) => preset.language)));
const DATALIST_FRAMEWORKS = Array.from(new Set(PROJECT_PRESETS.map((preset) => preset.framework)));
const DATALIST_DATABASES = Array.from(new Set(PROJECT_PRESETS.map((preset) => preset.database)));

/** Optional SQLite blueprint metadata; never a gate before the folder opens. */
export default function BlueprintDetails({
  draft,
  errors,
  busy,
  onField,
  onPreset,
  probing,
  probeFailed,
  runtimes,
}: BlueprintDetailsProps) {
  const missing = runtimes?.filter((runtime) => !runtime.ready) ?? [];
  return (
    <details
      data-project-blueprint-details
      className="rounded-md border border-line bg-bg/60 px-3 py-2"
    >
      <summary className="cursor-pointer select-none text-[12.5px] font-medium text-ink">
        Blueprint metadata (optional)
      </summary>
      <p className="mt-1 text-[11.5px] leading-4 text-muted">
        Saved in SQLite for schemas, notes and codegen. Opening the folder never requires a stack.
      </p>
      <div className="mt-3 space-y-3">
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
                  onClick={() => onPreset(preset)}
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

        <div className="grid gap-3 sm:grid-cols-2">
          <Field id="fnscope-project-language" label="Language (optional)" error={errors.language}>
            <input
              id="fnscope-project-language"
              type="text"
              list="fnscope-project-languages"
              value={draft.language}
              onChange={(event) => onField('language', event.target.value)}
              placeholder="TypeScript"
              spellCheck={false}
              autoComplete="off"
              className={INPUT_CLASS}
            />
          </Field>
          <Field id="fnscope-project-framework" label="Framework (optional)">
            <input
              id="fnscope-project-framework"
              type="text"
              list="fnscope-project-frameworks"
              value={draft.framework ?? ''}
              onChange={(event) => onField('framework', event.target.value)}
              placeholder="NestJS"
              spellCheck={false}
              autoComplete="off"
              className={INPUT_CLASS}
            />
          </Field>
        </div>

        <div className="grid gap-3 sm:grid-cols-2">
          <Field id="fnscope-project-database" label="Database (optional)">
            <input
              id="fnscope-project-database"
              type="text"
              list="fnscope-project-databases"
              value={draft.database ?? ''}
              onChange={(event) => onField('database', event.target.value)}
              placeholder="PostgreSQL + Prisma"
              spellCheck={false}
              autoComplete="off"
              className={INPUT_CLASS}
            />
          </Field>
          <Field id="fnscope-project-notes" label="Architecture notes (optional)">
            <input
              id="fnscope-project-notes"
              type="text"
              value={draft.notes ?? ''}
              onChange={(event) => onField('notes', event.target.value)}
              placeholder="What this system is for"
              spellCheck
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
              Could not check local tools. Opening the folder still works.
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
                  ? `${missing.map((runtime) => runtime.label).join(', ')} not found on PATH — optional and installable later.`
                  : 'Every checked tool is on PATH.'}
              </p>
            </>
          ) : null}
        </div>
      </div>
    </details>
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
