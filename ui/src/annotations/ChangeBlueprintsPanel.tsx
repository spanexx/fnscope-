import React, { useCallback, useEffect, useState } from 'react';
import { Check, ChevronDown, ChevronUp, FileDiff, Loader2, Plus, ShieldCheck, XCircle } from 'lucide-react';
import Button from '../components/Button';
import { INPUT, LABEL, TEXTAREA } from '../components/formStyles';
import {
  applyChangeBlueprint,
  createChangeBlueprint,
  fetchChangeBlueprints,
  promoteChangeBlueprint,
  rejectChangeBlueprint,
} from '../api';
import {
  changeStatusLabel,
  clipHunk,
  isCompactPreview,
  patchPreviewLine,
  type ChangeBlueprint,
} from '../blueprints/changeBlueprints';
import type { Annotation } from './annotations';
import type { ScopeDescriptor } from '../types/index';

interface ChangeBlueprintsPanelProps {
  scope: ScopeDescriptor | null;
  annotations: Annotation[];
  onChanged?: () => void;
}

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** Preview/apply/promote flow for annotation-driven targeted source edits. */
export default function ChangeBlueprintsPanel({
  scope,
  annotations,
  onChanged,
}: ChangeBlueprintsPanelProps) {
  const [blueprints, setBlueprints] = useState<ChangeBlueprint[]>([]);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [formOpen, setFormOpen] = useState(false);
  const [expandedId, setExpandedId] = useState<string | null>(null);
  const [annotationId, setAnnotationId] = useState('');
  const [title, setTitle] = useState('');
  const [summary, setSummary] = useState('');
  const [filePath, setFilePath] = useState('');
  const [oldText, setOldText] = useState('');
  const [replacement, setReplacement] = useState('');
  const [startLine, setStartLine] = useState('');
  const [endLine, setEndLine] = useState('');

  const load = useCallback(async () => {
    if (!scope || scope.compatibility) return;
    setLoading(true);
    try {
      const result = await fetchChangeBlueprints(scope, 'all');
      setBlueprints(result.changeBlueprints);
    } catch (caught) {
      setError(errorText(caught));
    } finally {
      setLoading(false);
    }
  }, [scope]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    if (annotationId && annotations.some((entry) => entry.id === annotationId)) return;
    setAnnotationId(annotations[0]?.id ?? '');
  }, [annotations, annotationId]);

  const resetForm = () => {
    setTitle('');
    setSummary('');
    setFilePath('');
    setOldText('');
    setReplacement('');
    setStartLine('');
    setEndLine('');
  };

  const openForm = () => {
    resetForm();
    setError(null);
    setNotice(null);
    setAnnotationId(annotations[0]?.id ?? '');
    setFormOpen(true);
  };

  const submitPreview = async () => {
    if (!scope || busy) return;
    if (!title.trim() || !filePath.trim() || !oldText) {
      setError('Title, file path and the exact old hunk are required for a preview.');
      return;
    }
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const parsedStart = startLine.trim() ? Number(startLine) : undefined;
      const parsedEnd = endLine.trim() ? Number(endLine) : parsedStart;
      const patch = {
        filePath: filePath.trim(),
        oldText,
        replacement,
        ...(parsedStart !== undefined && Number.isFinite(parsedStart)
          ? {
              startLine: parsedStart,
              endLine:
                parsedEnd !== undefined && Number.isFinite(parsedEnd)
                  ? parsedEnd
                  : parsedStart,
            }
          : {}),
      };
      const created = await createChangeBlueprint(scope, {
        title: title.trim(),
        summary: summary.trim(),
        annotationIds: annotationId ? [annotationId] : [],
        patches: [patch],
      });
      setFormOpen(false);
      resetForm();
      await load();
      setExpandedId(created.id);
      setNotice(`Preview ${created.id} created; apply is still required.`);
    } catch (caught) {
      setError(errorText(caught));
    } finally {
      setBusy(false);
    }
  };

  const act = async (blueprint: ChangeBlueprint, action: 'apply' | 'promote' | 'reject') => {
    if (!scope || busy) return;
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const updated =
        action === 'apply'
          ? await applyChangeBlueprint(scope, blueprint.id)
          : action === 'promote'
            ? await promoteChangeBlueprint(scope, blueprint.id)
            : await rejectChangeBlueprint(scope, blueprint.id);
      await load();
      onChanged?.();
      window.dispatchEvent(new CustomEvent('fnscope:context-library-changed'));
      setNotice(
        action === 'apply'
          ? `Applied ${updated.id}: targeted hunks written and project rescanned.`
          : action === 'promote'
            ? `Promoted ${updated.id}.`
            : `Rejected ${updated.id}; no files were changed.`
      );
    } catch (caught) {
      setError(errorText(caught));
      await load();
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="space-y-3 border-t border-line pt-4" aria-label="Change Blueprint previews">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div>
          <h4 className="flex items-center gap-2 text-[14px] font-semibold text-ink">
            <FileDiff className="h-4 w-4 text-accent" aria-hidden="true" />
            Change Blueprint previews
          </h4>
          <p className="mt-1 max-w-[700px] text-[12px] leading-5 text-muted">
            Every annotation-driven edit starts as a preview (a compact one-item preview for small
            edits). Apply verifies the base hash and exact hunk, writes only that targeted
            replacement, rescans the project, then resolves linked annotations as verified apply.
            Full-file rewrites are rejected.
          </p>
        </div>
        <Button variant="primary" size="sm" disabled={busy || loading} onClick={openForm}>
          <Plus className="h-3.5 w-3.5" aria-hidden="true" />
          Preview edit
        </Button>
      </div>

      {error ? (
        <div
          role="alert"
          className="flex items-start gap-2.5 rounded-lg border border-err/35 bg-err/10 px-3.5 py-2.5 text-[12.5px] leading-5 text-ink"
        >
          <XCircle className="mt-0.5 h-4 w-4 shrink-0 text-err" aria-hidden="true" />
          <span className="whitespace-pre-wrap">{error}</span>
        </div>
      ) : null}
      {notice ? (
        <div
          role="status"
          className="rounded-lg border border-ok/35 bg-ok/10 px-3.5 py-2.5 text-[12.5px] leading-5 text-ink"
        >
          {notice}
        </div>
      ) : null}

      {formOpen ? (
        <div className="rounded-xl border border-line bg-bg p-4">
          <h5 className="text-[13px] font-semibold text-ink">Preview annotation-driven edit</h5>
          <div className="mt-3 grid gap-3">
            <div className="grid gap-3 sm:grid-cols-2">
              <div>
                <label htmlFor="fnscope-change-annotation" className={LABEL}>
                  Linked annotation
                </label>
                <select
                  id="fnscope-change-annotation"
                  value={annotationId}
                  onChange={(event) => setAnnotationId(event.target.value)}
                  className={`${INPUT} h-9 text-[12.5px]`}
                >
                  <option value="">No annotation link</option>
                  {annotations.map((annotation) => (
                    <option key={annotation.id} value={annotation.id}>
                      {annotation.title} ({annotation.status})
                    </option>
                  ))}
                </select>
              </div>
              <div>
                <label htmlFor="fnscope-change-title" className={LABEL}>
                  Preview title
                </label>
                <input
                  id="fnscope-change-title"
                  type="text"
                  value={title}
                  onChange={(event) => setTitle(event.target.value)}
                  placeholder="Add status enum to Room model"
                  className={`${INPUT} h-9 text-[13px]`}
                />
              </div>
            </div>
            <div>
              <label htmlFor="fnscope-change-file" className={LABEL}>
                File path (project-relative)
              </label>
              <input
                id="fnscope-change-file"
                type="text"
                value={filePath}
                onChange={(event) => setFilePath(event.target.value)}
                placeholder="src/models/room.ts"
                className={`${INPUT} h-9 font-mono text-[12.5px]`}
              />
            </div>
            <div className="grid gap-3 sm:grid-cols-2">
              <div>
                <label htmlFor="fnscope-change-old" className={LABEL}>
                  Exact hunk to replace
                </label>
                <textarea
                  id="fnscope-change-old"
                  rows={4}
                  value={oldText}
                  onChange={(event) => setOldText(event.target.value)}
                  placeholder="status: string;"
                  className={`${TEXTAREA} font-mono text-[12px] leading-5`}
                />
              </div>
              <div>
                <label htmlFor="fnscope-change-new" className={LABEL}>
                  Replacement
                </label>
                <textarea
                  id="fnscope-change-new"
                  rows={4}
                  value={replacement}
                  onChange={(event) => setReplacement(event.target.value)}
                  placeholder="status: 'open' | 'ready';"
                  className={`${TEXTAREA} font-mono text-[12px] leading-5`}
                />
              </div>
            </div>
            <div className="grid gap-3 sm:grid-cols-[140px_140px_1fr]">
              <div>
                <label htmlFor="fnscope-change-start" className={LABEL}>
                  Start line (optional)
                </label>
                <input
                  id="fnscope-change-start"
                  type="number"
                  min={1}
                  value={startLine}
                  onChange={(event) => setStartLine(event.target.value)}
                  className={`${INPUT} h-9 text-[12.5px]`}
                />
              </div>
              <div>
                <label htmlFor="fnscope-change-end" className={LABEL}>
                  End line (optional)
                </label>
                <input
                  id="fnscope-change-end"
                  type="number"
                  min={1}
                  value={endLine}
                  onChange={(event) => setEndLine(event.target.value)}
                  className={`${INPUT} h-9 text-[12.5px]`}
                />
              </div>
              <div>
                <label htmlFor="fnscope-change-summary" className={LABEL}>
                  Summary (optional)
                </label>
                <input
                  id="fnscope-change-summary"
                  type="text"
                  value={summary}
                  onChange={(event) => setSummary(event.target.value)}
                  placeholder="Small targeted hunk"
                  className={`${INPUT} h-9 text-[12.5px]`}
                />
              </div>
            </div>
            <div className="flex flex-wrap items-center gap-2 border-t border-line/70 pt-3">
              <Button variant="primary" size="sm" disabled={busy} onClick={() => void submitPreview()}>
                Generate preview
              </Button>
              <Button
                size="sm"
                disabled={busy}
                onClick={() => {
                  setFormOpen(false);
                  setError(null);
                }}
              >
                Cancel
              </Button>
              {busy ? (
                <span className="flex items-center gap-1.5 text-[12px] text-muted">
                  <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
                  Working
                </span>
              ) : null}
            </div>
          </div>
        </div>
      ) : null}

      {blueprints.length === 0 ? (
        <p className="rounded-xl border border-dashed border-line px-4 py-4 text-center text-[12px] text-muted">
          No Change Blueprint previews yet.
        </p>
      ) : (
        <div className="space-y-2">
          {blueprints.map((blueprint) => {
            const open = expandedId === blueprint.id;
            const compact = isCompactPreview(blueprint);
            return (
              <article key={blueprint.id} className="overflow-hidden rounded-xl border border-line bg-bg">
                <button
                  type="button"
                  aria-expanded={open}
                  onClick={() => setExpandedId(open ? null : blueprint.id)}
                  className="flex w-full items-start justify-between gap-3 px-4 py-2.5 text-left transition-colors hover:bg-raised/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-accent/50"
                >
                  <span className="min-w-0">
                    <span className="flex flex-wrap items-center gap-2">
                      <span className="font-medium text-ink">{blueprint.title}</span>
                      <span
                        className={`rounded border px-1.5 py-0.5 text-[10px] uppercase tracking-[0.04em] ${
                          blueprint.status === 'preview'
                            ? 'border-accent/30 bg-accent/10 text-accent'
                            : blueprint.status === 'applied'
                              ? 'border-ok/35 bg-ok/10 text-ok'
                              : blueprint.status === 'promoted'
                                ? 'border-accent/40 bg-accent/15 text-accent'
                                : blueprint.status === 'stale'
                                  ? 'border-warn/35 bg-warn/10 text-warn'
                                  : 'border-line bg-surface text-muted'
                        }`}
                      >
                        {changeStatusLabel(blueprint.status)}
                      </span>
                      <span className="font-mono text-[10px] text-faint">
                        {blueprint.patches.length} patch{blueprint.patches.length === 1 ? '' : 'es'}
                        {compact ? ' · compact' : ''}
                      </span>
                    </span>
                    <span className="mt-0.5 block text-[12px] text-muted">
                      {blueprint.summary || blueprint.patches.map(patchPreviewLine).join(' · ')}
                    </span>
                  </span>
                  <span className="mt-0.5 shrink-0 text-faint">
                    {open ? <ChevronUp className="h-4 w-4" aria-hidden="true" /> : <ChevronDown className="h-4 w-4" aria-hidden="true" />}
                  </span>
                </button>
                {open ? (
                  <div className="border-t border-line/70 px-4 py-3">
                    {blueprint.annotationIds.length ? (
                      <p className="font-mono text-[10.5px] text-faint">
                        linked annotations: {blueprint.annotationIds.join(', ')}
                      </p>
                    ) : null}
                    <div className="mt-2 space-y-2">
                      {blueprint.patches.map((patch) => (
                        <div key={patch.id} className="rounded-lg border border-line/70 bg-surface p-2.5">
                          <p className="font-mono text-[11px] text-muted">{patchPreviewLine(patch)}</p>
                          <p className="mt-1.5 text-[11.5px] leading-5 text-ink">
                            <span className="text-faint">replace</span>{' '}
                            <code className="rounded bg-err/10 px-1 py-0.5 text-[11px] text-err">
                              {clipHunk(patch.oldText, 120)}
                            </code>
                          </p>
                          <p className="mt-1 text-[11.5px] leading-5 text-ink">
                            <span className="text-faint">with</span>{' '}
                            <code className="rounded bg-ok/10 px-1 py-0.5 text-[11px] text-ok">
                              {clipHunk(patch.replacement, 120) || '(delete)'}
                            </code>
                          </p>
                        </div>
                      ))}
                    </div>
                    <div className="mt-3 flex flex-wrap items-center gap-2">
                      {blueprint.status === 'preview' ? (
                        <>
                          <Button size="sm" disabled={busy} onClick={() => void act(blueprint, 'apply')}>
                            <ShieldCheck className="h-3.5 w-3.5" aria-hidden="true" />
                            Apply targeted hunks
                          </Button>
                          <Button size="sm" disabled={busy} onClick={() => void act(blueprint, 'reject')}>
                            <XCircle className="h-3.5 w-3.5" aria-hidden="true" />
                            Reject
                          </Button>
                        </>
                      ) : null}
                      {blueprint.status === 'applied' ? (
                        <Button size="sm" disabled={busy} onClick={() => void act(blueprint, 'promote')}>
                          <Check className="h-3.5 w-3.5" aria-hidden="true" />
                          Promote
                        </Button>
                      ) : null}
                      {blueprint.appliedAt ? (
                        <span className="font-mono text-[10.5px] text-faint">
                          applied {blueprint.appliedAt}
                        </span>
                      ) : null}
                      {blueprint.promotedAt ? (
                        <span className="font-mono text-[10.5px] text-faint">
                          promoted {blueprint.promotedAt}
                        </span>
                      ) : null}
                    </div>
                  </div>
                ) : null}
              </article>
            );
          })}
        </div>
      )}
    </section>
  );
}
