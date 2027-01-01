import React, { useState } from 'react';
import {
  AlertCircle,
  Archive,
  CheckCircle2,
  FileText,
  RefreshCw,
  Settings2,
  Trash2,
} from 'lucide-react';
import Badge from '../components/Badge';
import type { ScopeDescriptor } from '../types/index';
import {
  deleteArchivedSkill,
  detachStrategy,
  saveStrategyManifest,
  selectStrategy,
} from './strategyApi';
import {
  STRATEGY_FILE_PATH,
  starterStrategyManifest,
  type ArchivedSkill,
  type StrategyManifestStatus,
  type StrategyRecord,
} from './strategies';

interface StrategyPanelProps {
  scope: ScopeDescriptor;
  strategies: StrategyRecord[];
  activeStrategyId: string;
  manifest: StrategyManifestStatus;
  archivedSkills: ArchivedSkill[];
  busy?: boolean;
  onReload: () => Promise<void> | void;
  onStrategyChanged?: (strategyId: string) => void;
  onOpenFile: (path: string) => void;
}

const ROUTE_LABELS: Array<['new_feature' | 'bug_or_gap', string]> = [
  ['new_feature', 'New feature'],
  ['bug_or_gap', 'Bug or gap'],
];

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** Active strategy selector, manifest routes/validation, editor shortcut and archived skills. */
export default function StrategyPanel({
  scope,
  strategies,
  activeStrategyId,
  manifest,
  archivedSkills,
  busy,
  onReload,
  onStrategyChanged,
  onOpenFile,
}: StrategyPanelProps) {
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const activeStrategy = strategies.find((item) => item.id === activeStrategyId);
  const manifestRoutes = manifest.manifest?.routes ?? activeStrategy?.routes;
  const supporting = manifest.manifest?.supporting_skills ?? activeStrategy?.supportingSkills ?? [];
  const availability = new Map(manifest.resolvedSkills.map((item) => [item.slug, item]));

  async function changeStrategy(strategyId: string) {
    setSaving(true);
    setError(null);
    setNotice(null);
    try {
      await selectStrategy(scope, strategyId);
      onStrategyChanged?.(strategyId);
      await onReload();
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setSaving(false);
    }
  }

  async function detach() {
    setSaving(true);
    setError(null);
    setNotice(null);
    try {
      const result = await detachStrategy(scope);
      onStrategyChanged?.(result.state?.activeStrategyId ?? 'feature-pipeline');
      setNotice(result.detached ? 'Strategy detached; default routes restored.' : 'No manifest was present; default routes active.');
      await onReload();
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setSaving(false);
    }
  }

  async function openManifest() {
    setSaving(true);
    setError(null);
    setNotice(null);
    let created = false;
    try {
      if (!manifest.present) {
        const result = await saveStrategyManifest(scope, starterStrategyManifest(manifest.manifest));
        if (result.state?.activeStrategyId) onStrategyChanged?.(result.state.activeStrategyId);
        window.dispatchEvent(
          new CustomEvent('fnscope:workspace-changed', { detail: { paths: [STRATEGY_FILE_PATH] } })
        );
        created = true;
      }
      await onReload();
    } catch (caught) {
      setError(errorMessage(caught));
      setSaving(false);
      return;
    }
    if (created) setNotice(`${STRATEGY_FILE_PATH} created; opening it for editing.`);
    setSaving(false);
    onOpenFile(STRATEGY_FILE_PATH);
  }

  async function removeArchived(skillId: string, name: string) {
    setSaving(true);
    setError(null);
    try {
      await deleteArchivedSkill(scope, skillId);
      setNotice(`Deleted archived skill ${name}.`);
      await onReload();
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="space-y-3" data-strategy-panel>
      <div className="flex flex-wrap items-center gap-2 rounded-xl border border-line bg-surface px-4 py-3">
        <Settings2 className="h-4 w-4 text-muted" aria-hidden="true" />
        <span className="text-[12px] font-medium text-ink">Implementation strategy</span>
        <select
          aria-label="Implementation strategy"
          className="rounded-md border border-line-strong bg-bg px-2 py-1 text-[12px] text-ink"
          value={activeStrategyId}
          disabled={saving || busy || strategies.length === 0}
          onChange={(event) => void changeStrategy(event.target.value)}
        >
          {strategies.length === 0 ? (
            <option value={activeStrategyId}>{activeStrategyId}</option>
          ) : null}
          {strategies.map((strategy) => (
            <option key={strategy.id} value={strategy.id}>
              {strategy.name} ({strategy.builtin ? 'builtin' : strategy.source})
            </option>
          ))}
        </select>
        {activeStrategy ? (
          <span className="text-[12px] text-muted">{activeStrategy.description}</span>
        ) : null}
        <button
          type="button"
          disabled={saving || busy}
          onClick={() => void openManifest()}
          title={`Open ${STRATEGY_FILE_PATH} in the file editor`}
          data-strategy-manifest-open
          className="ml-auto rounded-md border border-line-strong bg-bg px-2.5 py-1 text-[11.5px] text-ink hover:bg-raised disabled:opacity-50"
        >
          {manifest.present ? 'Edit manifest' : 'Add manifest'}
        </button>
        {manifest.present ? (
          <button
            type="button"
            disabled={saving || busy}
            onClick={() => void detach()}
            className="rounded-md border border-warn/40 bg-warn/10 px-2.5 py-1 text-[11.5px] text-warn hover:bg-warn/20 disabled:opacity-50"
          >
            Detach strategy
          </button>
        ) : null}
      </div>

      {error ? (
        <div
          role="alert"
          className="flex items-start gap-2 rounded-lg border border-err/35 bg-err/10 px-3 py-2 text-[12px] leading-5 text-ink"
        >
          <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-err" aria-hidden="true" />
          <span className="whitespace-pre-wrap">{error}</span>
        </div>
      ) : null}
      {notice ? <p className="text-[12px] text-ok">{notice}</p> : null}

      <section className="rounded-xl border border-line bg-bg p-4" data-strategy-manifest>
        <div className="flex flex-wrap items-center gap-2">
          <FileText className="h-4 w-4 text-accent" aria-hidden="true" />
          <h4 className="text-[13px] font-semibold text-ink">Strategy manifest</h4>
          <code className="font-mono text-[10.5px] text-faint">.agents/strategy.yaml</code>
          <Badge tone={manifest.valid ? 'ok' : 'warn'}>
            {manifest.source === 'project' ? (manifest.present ? 'project' : 'project (not saved)') : 'default fallback'}
          </Badge>
          <Badge tone={manifest.valid ? 'ok' : 'err'}>
            {manifest.valid ? 'valid' : 'invalid'}
          </Badge>
        </div>
        {manifest.error ? (
          <p className="mt-2 rounded-lg border border-err/35 bg-err/10 px-3 py-2 text-[12px] text-ink" role="alert">
            {manifest.error}
          </p>
        ) : null}
        {manifest.manifest ? (
          <div className="mt-2">
            <div className="flex flex-wrap items-center gap-1.5">
              <span className="text-[13px] font-medium text-ink">{manifest.manifest.name}</span>
              <Badge tone="neutral">id {manifest.manifest.id}</Badge>
            </div>
            {manifest.manifest.description ? (
              <p className="mt-1 text-[12px] leading-5 text-muted">{manifest.manifest.description}</p>
            ) : null}
          </div>
        ) : null}
        {manifestRoutes ? (
          <div className="mt-3 grid gap-2 sm:grid-cols-2">
            {ROUTE_LABELS.map(([key, label]) => {
              const route = manifestRoutes[key];
              return (
                <div key={key} className="rounded-lg border border-line bg-surface px-3 py-2" data-strategy-route={key}>
                  <div className="flex flex-wrap items-center gap-1.5">
                    <span className="text-[11.5px] font-medium text-ink">{label}</span>
                    <code className="font-mono text-[10.5px] text-faint">{key}</code>
                    <Badge tone="info">{route.skill || 'unset'}</Badge>
                  </div>
                  <p className="mt-1 text-[11.5px] text-muted">
                    Required docs:{' '}
                    {route.required_docs.length ? route.required_docs.join(', ') : 'none'}
                    {route.sync_docs ? ' · sync docs' : ''}
                  </p>
                </div>
              );
            })}
          </div>
        ) : null}
        {supporting.length ? (
          <div className="mt-3">
            <span className="text-[11.5px] font-medium text-ink">Supporting skills</span>
            <div className="mt-1 flex flex-wrap gap-1.5">
              {supporting.map((slug) => {
                const binding = availability.get(slug);
                const available = binding ? binding.available : !manifest.missingSkills.includes(slug);
                return (
                  <span
                    key={slug}
                    className={`inline-flex items-center gap-1 rounded-md border px-2 py-0.5 font-mono text-[10.5px] ${
                      available
                        ? 'border-ok/30 bg-ok/10 text-ok'
                        : 'border-err/35 bg-err/10 text-err'
                    }`}
                    title={binding?.source ? `${binding.source} · ${binding.name || binding.skillId}` : slug}
                  >
                    {available ? (
                      <CheckCircle2 className="h-3 w-3" aria-hidden="true" />
                    ) : (
                      <AlertCircle className="h-3 w-3" aria-hidden="true" />
                    )}
                    {slug}
                    {available ? '' : ' (missing)'}
                  </span>
                );
              })}
            </div>
          </div>
        ) : null}
      </section>

      <section className="rounded-xl border border-line bg-bg p-4" data-archived-skills>
        <div className="flex flex-wrap items-center gap-2">
          <Archive className="h-4 w-4 text-muted" aria-hidden="true" />
          <h4 className="text-[13px] font-semibold text-ink">Archived skills</h4>
          <Badge tone="neutral">{archivedSkills.length}</Badge>
          <button
            type="button"
            disabled={saving || busy}
            onClick={() => void onReload()}
            title="Refresh archived skills"
            className="ml-auto inline-flex items-center gap-1 rounded-md border border-line-strong bg-bg px-2 py-1 text-[11px] text-muted hover:text-ink disabled:opacity-50"
          >
            <RefreshCw className="h-3 w-3" aria-hidden="true" />
            Refresh
          </button>
        </div>
        <p className="mt-1 text-[11.5px] leading-5 text-muted">
          Replaced or detached strategy manifests archive affected custom skills instead of deleting
          them. Archived skills stay hidden from active routing and can be inspected or deleted here;
          built-ins are never archived.
        </p>
        {archivedSkills.length === 0 ? (
          <p className="mt-2 text-[12px] text-faint">No archived skills in this project.</p>
        ) : (
          <ul className="mt-2 space-y-2">
            {archivedSkills.map((skill) => (
              <li key={skill.id} className="rounded-lg border border-line bg-surface px-3 py-2">
                <div className="flex flex-wrap items-center gap-2">
                  <details className="min-w-0 flex-1">
                    <summary className="cursor-pointer text-[12.5px] font-medium text-ink">
                      {skill.name} <span className="font-mono text-[10.5px] text-faint">{skill.id}</span>
                    </summary>
                    <p className="mt-1 text-[11.5px] text-muted">{skill.description || 'No description.'}</p>
                    <pre className="mt-2 max-h-48 overflow-auto whitespace-pre-wrap rounded-md border border-line bg-bg p-2 font-mono text-[10.5px] text-ink">
                      {skill.instructions}
                    </pre>
                  </details>
                  <button
                    type="button"
                    disabled={saving || busy}
                    onClick={() => void removeArchived(skill.id, skill.name)}
                    title={`Delete archived skill ${skill.name}`}
                    aria-label={`Delete archived skill ${skill.name}`}
                    className="inline-flex items-center gap-1 rounded-md border border-err/35 bg-err/10 px-2 py-1 text-[11px] text-err hover:bg-err/20 disabled:opacity-50"
                  >
                    <Trash2 className="h-3 w-3" aria-hidden="true" />
                    Delete
                  </button>
                </div>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
