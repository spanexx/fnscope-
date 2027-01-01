import React, { useMemo, useState } from 'react';
import { AlertCircle, CheckCircle2 } from 'lucide-react';
import type { ScopeDescriptor } from '../types/index';
import type { SkillRecord } from './goals';
import {
  STRATEGY_REQUIRED_DOCS,
  draftFromManifest,
  manifestFromDraft,
  type StrategyManifest,
  type StrategyManifestDraft,
  type StrategyManifestStatus,
  type StrategySaveResult,
} from './strategies';
import { saveStrategyManifest, validateStrategyManifest } from './strategyApi';

interface StrategyManifestFormProps {
  scope: ScopeDescriptor;
  manifest?: StrategyManifest;
  skills: SkillRecord[];
  onSaved: (result: StrategySaveResult) => void;
  onCancel: () => void;
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** Compact form for adding or replacing `.agents/strategy.yaml`. */
export default function StrategyManifestForm({
  scope,
  manifest,
  skills,
  onSaved,
  onCancel,
}: StrategyManifestFormProps) {
  const [draft, setDraft] = useState<StrategyManifestDraft>(() => draftFromManifest(manifest));
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [validation, setValidation] = useState<StrategyManifestStatus | null>(null);

  const availableSlugs = useMemo(() => {
    const seen = new Set<string>();
    for (const skill of skills) {
      if (!skill.builtin) seen.add(skill.name.trim().toLowerCase().replace(/[^a-z0-9]+/g, '-'));
      if (skill.builtin) seen.add(skill.id);
    }
    for (const role of ['feature-pipeline', 'surgical-change']) seen.add(role);
    return Array.from(seen).filter(Boolean).sort();
  }, [skills]);

  function update(patch: Partial<StrategyManifestDraft>) {
    setDraft((previous) => ({ ...previous, ...patch }));
    setValidation(null);
  }

  function toggleDoc(which: 'newFeatureDocs' | 'bugOrGapDocs', doc: string) {
    setDraft((previous) => {
      const current = previous[which];
      const next = current.includes(doc)
        ? current.filter((item) => item !== doc)
        : [...current, doc];
      return { ...previous, [which]: next };
    });
    setValidation(null);
  }

  function toggleSupporting(slug: string) {
    setDraft((previous) => {
      const current = previous.supportingSkills;
      const next = current.includes(slug)
        ? current.filter((item) => item !== slug)
        : [...current, slug];
      return { ...previous, supportingSkills: next };
    });
    setValidation(null);
  }

  async function validate() {
    setSaving(true);
    setError(null);
    try {
      const status = await validateStrategyManifest(scope, manifestFromDraft(draft));
      setValidation(status);
      if (!status.valid && status.error) setError(status.error);
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setSaving(false);
    }
  }

  async function save(event: React.FormEvent) {
    event.preventDefault();
    setSaving(true);
    setError(null);
    try {
      const result = await saveStrategyManifest(scope, manifestFromDraft(draft));
      onSaved(result);
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setSaving(false);
    }
  }

  const routeInputs = (
    key: 'new_feature' | 'bug_or_gap',
    label: string,
    skillValue: string,
    onSkill: (value: string) => void,
    docs: string[],
    docsKey: 'newFeatureDocs' | 'bugOrGapDocs',
    syncValue: boolean,
    onSync: (value: boolean) => void
  ) => (
    <fieldset key={key} className="rounded-lg border border-line bg-bg p-3">
      <legend className="px-1 text-[11.5px] font-medium text-ink">{label}</legend>
      <label className="block">
        <span className="text-[11px] text-muted">Route skill slug</span>
        <input
          aria-label={`${label} skill`}
          className="mt-1 w-full rounded-md border border-line-strong bg-surface px-2 py-1 font-mono text-[12px] text-ink"
          value={skillValue}
          list="fnscope-strategy-skill-options"
          onChange={(event) => onSkill(event.target.value)}
          placeholder={key === 'new_feature' ? 'feature-pipeline' : 'surgical-change'}
          spellCheck={false}
        />
      </label>
      <div className="mt-2 flex flex-wrap items-center gap-2">
        <span className="text-[11px] text-muted">Required docs</span>
        {STRATEGY_REQUIRED_DOCS.map((doc) => (
          <label key={doc} className="inline-flex items-center gap-1 text-[11.5px] text-ink">
            <input
              type="checkbox"
              checked={docs.includes(doc)}
              onChange={() => toggleDoc(docsKey, doc)}
            />
            {doc}
          </label>
        ))}
      </div>
      <label className="mt-2 inline-flex items-center gap-1.5 text-[11.5px] text-ink">
        <input
          type="checkbox"
          checked={syncValue}
          onChange={(event) => onSync(event.target.checked)}
        />
        Sync docs with each change
      </label>
    </fieldset>
  );

  return (
    <form
      onSubmit={(event) => void save(event)}
      className="space-y-3 rounded-xl border border-line bg-surface p-4"
      data-strategy-manifest-form
    >
      <div className="flex items-center justify-between gap-2">
        <h4 className="text-[13px] font-semibold text-ink">Add or replace strategy manifest</h4>
        <span className="font-mono text-[10.5px] text-faint">.agents/strategy.yaml</span>
      </div>
      <div className="grid gap-2 sm:grid-cols-2">
        <label className="block">
          <span className="text-[11px] text-muted">Strategy id</span>
          <input
            aria-label="Strategy id"
            className="mt-1 w-full rounded-md border border-line-strong bg-bg px-2 py-1 font-mono text-[12px] text-ink"
            value={draft.id}
            onChange={(event) => update({ id: event.target.value })}
            placeholder="team-flow"
            spellCheck={false}
          />
        </label>
        <label className="block">
          <span className="text-[11px] text-muted">Name</span>
          <input
            aria-label="Strategy name"
            className="mt-1 w-full rounded-md border border-line-strong bg-bg px-2 py-1 text-[12px] text-ink"
            value={draft.name}
            onChange={(event) => update({ name: event.target.value })}
            placeholder="Team Flow"
          />
        </label>
      </div>
      <label className="block">
        <span className="text-[11px] text-muted">Description</span>
        <input
          aria-label="Strategy description"
          className="mt-1 w-full rounded-md border border-line-strong bg-bg px-2 py-1 text-[12px] text-ink"
          value={draft.description}
          onChange={(event) => update({ description: event.target.value })}
          placeholder="Short purpose shown in the plan workspace"
        />
      </label>
      <datalist id="fnscope-strategy-skill-options">
        {availableSlugs.map((slug) => (
          <option key={slug} value={slug} />
        ))}
      </datalist>
      <div className="grid gap-2 sm:grid-cols-2">
        {routeInputs(
          'new_feature',
          'New feature',
          draft.newFeatureSkill,
          (value) => update({ newFeatureSkill: value }),
          draft.newFeatureDocs,
          'newFeatureDocs',
          draft.newFeatureSyncDocs,
          (value) => update({ newFeatureSyncDocs: value })
        )}
        {routeInputs(
          'bug_or_gap',
          'Bug or gap',
          draft.bugOrGapSkill,
          (value) => update({ bugOrGapSkill: value }),
          draft.bugOrGapDocs,
          'bugOrGapDocs',
          draft.bugOrGapSyncDocs,
          (value) => update({ bugOrGapSyncDocs: value })
        )}
      </div>
      <div>
        <span className="text-[11px] text-muted">
          Supporting skills (route skills are included automatically)
        </span>
        <div className="mt-1 flex max-h-28 flex-wrap gap-1.5 overflow-y-auto rounded-lg border border-line bg-bg p-2">
          {availableSlugs.map((slug) => (
            <label
              key={slug}
              className="inline-flex items-center gap-1 rounded border border-line px-1.5 py-0.5 font-mono text-[10.5px] text-ink"
            >
              <input
                type="checkbox"
                checked={draft.supportingSkills.includes(slug)}
                onChange={() => toggleSupporting(slug)}
              />
              {slug}
            </label>
          ))}
        </div>
      </div>
      {validation?.valid ? (
        <p className="flex items-center gap-1.5 text-[12px] text-ok">
          <CheckCircle2 className="h-3.5 w-3.5" aria-hidden="true" />
          Manifest is valid.
        </p>
      ) : null}
      {error ? (
        <div
          role="alert"
          className="flex items-start gap-2 rounded-lg border border-err/35 bg-err/10 px-3 py-2 text-[12px] text-ink"
        >
          <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-err" aria-hidden="true" />
          <span className="whitespace-pre-wrap">{error}</span>
        </div>
      ) : null}
      <div className="flex flex-wrap items-center gap-2">
        <button
          type="submit"
          disabled={saving}
          className="rounded-md border border-accent/40 bg-accent/10 px-3 py-1.5 text-[12px] font-medium text-accent hover:bg-accent/20 disabled:opacity-50"
        >
          {saving ? 'Saving…' : 'Validate and save'}
        </button>
        <button
          type="button"
          disabled={saving}
          onClick={() => void validate()}
          className="rounded-md border border-line-strong bg-bg px-3 py-1.5 text-[12px] text-ink hover:bg-raised disabled:opacity-50"
        >
          Validate only
        </button>
        <button
          type="button"
          onClick={onCancel}
          className="rounded-md px-2 py-1.5 text-[12px] text-muted hover:text-ink"
        >
          Cancel
        </button>
      </div>
    </form>
  );
}
