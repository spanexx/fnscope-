import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  Check,
  Loader2,
  Plus,
  RefreshCw,
  ShieldAlert,
  Wrench,
  X,
} from 'lucide-react';
import IconButton from '../components/IconButton';
import { useToast } from '../components/Toast';
import type { Annotation } from '../annotations/annotations';
import {
  filterInspectionIssues,
  inspectionCounts,
  isAutoFixableIssue,
  issueTargetLabel,
  partitionInspectionIssues,
  type InspectionFilter,
} from '../blueprints/blueprintInspect';
import type { BlueprintInspection, BlueprintIssue } from '../types/index';
import { useFocusTrap } from '../state/useFocusTrap';

export interface BlueprintIssuesModalProps {
  open: boolean;
  onClose(): void;
  /** `target · project` subtitle. */
  subtitle: string;
  inspection: BlueprintInspection | null;
  inspecting: boolean;
  fixing: boolean;
  annotating: boolean;
  error: string | null;
  dismissed: ReadonlySet<string>;
  onRecheck(): void | Promise<unknown>;
  onFix(issueIds: string[]): Promise<{ applied: string[]; skipped: string[] }>;
  onAnnotate(
    issueIds: string[]
  ): Promise<{ annotations: Annotation[]; skipped: string[] }>;
  onDismissIssue(issueId: string): void;
}

const SEVERITY_CHIP: Record<BlueprintIssue['severity'], string> = {
  error: 'border-err/40 bg-err/10 text-err',
  warning: 'border-warn/40 bg-warn/10 text-warn',
  info: 'border-line-strong bg-raised text-muted',
};

const SEVERITY_LABEL: Record<BlueprintIssue['severity'], string> = {
  error: 'ERROR',
  warning: 'WARN',
  info: 'INFO',
};

const FILTERS: Array<{ id: InspectionFilter; label: string }> = [
  { id: 'all', label: 'All' },
  { id: 'error', label: 'Errors' },
  { id: 'warning', label: 'Warnings' },
  { id: 'info', label: 'Info' },
];

function plural(count: number, one: string, many = `${one}s`): string {
  return `${count} ${count === 1 ? one : many}`;
}

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** Issue keys recorded in created/skipped annotation bodies (`Issue key: ...`). */
function issueKeysFromAnnotations(annotations: readonly Annotation[]): string[] {
  const keys: string[] = [];
  for (const annotation of annotations) {
    for (const line of annotation.body.split(/\r?\n/)) {
      const match = /^Issue key:[ \t]*(.+)$/.exec(line.trim());
      if (match) keys.push(match[1].trim());
    }
  }
  return keys;
}

/**
 * Centered, dismissible Blueprint Issues modal. It replaces the inline
 * findings dropdown: deterministic checks, auto-fix batch, annotation queue and
 * session-local info dismissal all funnel through the shared provider state.
 */
export default function BlueprintIssuesModal({
  open,
  onClose,
  subtitle,
  inspection,
  inspecting,
  fixing,
  annotating,
  error,
  dismissed,
  onRecheck,
  onFix,
  onAnnotate,
  onDismissIssue,
}: BlueprintIssuesModalProps) {
  const { push } = useToast();
  const dialogRef = useRef<HTMLElement>(null);
  const [filter, setFilter] = useState<InspectionFilter>('all');
  const [selectedFixes, setSelectedFixes] = useState<ReadonlySet<string>>(() => new Set());
  const [selectedNotes, setSelectedNotes] = useState<ReadonlySet<string>>(() => new Set());
  const [annotatedIds, setAnnotatedIds] = useState<ReadonlySet<string>>(() => new Set());
  const [pendingFix, setPendingFix] = useState<string | null>(null);
  const [pendingNote, setPendingNote] = useState<string | null>(null);

  const busy = inspecting || fixing || annotating;
  const requestClose = () => {
    if (!busy) onClose();
  };
  useFocusTrap(dialogRef, open, requestClose, { initialFocus: true, restoreFocus: true });

  const visibleIssues = useMemo(
    () => (inspection ? inspection.issues.filter((issue) => !dismissed.has(issue.id)) : []),
    [inspection, dismissed]
  );
  const counts = useMemo(() => inspectionCounts(visibleIssues), [visibleIssues]);
  const filtered = useMemo(
    () => filterInspectionIssues(visibleIssues, filter),
    [visibleIssues, filter]
  );
  const { autoFixable, needReview } = useMemo(
    () => partitionInspectionIssues(filtered),
    [filtered]
  );
  const filteredAutoIds = useMemo(
    () => autoFixable.map((issue) => issue.id),
    [autoFixable]
  );
  const autoKey = useMemo(
    () => visibleIssues.filter(isAutoFixableIssue).map((issue) => issue.id).join('|'),
    [visibleIssues]
  );

  const lastAutoKey = useRef('');
  // Opening the modal defaults every auto-fixable issue to selected.
  useEffect(() => {
    if (!open) return;
    lastAutoKey.current = autoKey;
    setSelectedFixes(
      new Set(visibleIssues.filter(isAutoFixableIssue).map((issue) => issue.id))
    );
    setSelectedNotes(new Set());
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  // Re-check or partial fixes can introduce new auto-fixable issues; they join
  // the selection without discarding queued annotations the user already picked.
  useEffect(() => {
    if (!open || lastAutoKey.current === autoKey) return;
    lastAutoKey.current = autoKey;
    const newIds = visibleIssues
      .filter(isAutoFixableIssue)
      .map((issue) => issue.id);
    if (!newIds.length) return;
    setSelectedFixes((previous) => new Set([...previous, ...newIds]));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, autoKey, visibleIssues]);

  // A different project gets a fresh "annotation created" ledger.
  useEffect(() => {
    setAnnotatedIds(new Set());
  }, [subtitle]);

  // Opening on a never-run inspection kicks off the deterministic checks once.
  useEffect(() => {
    if (!open || inspection || inspecting || error) return;
    void onRecheck();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, inspection, inspecting, error]);

  const allVisibleAutoSelected =
    filteredAutoIds.length > 0 && filteredAutoIds.every((id) => selectedFixes.has(id));

  const toggleFix = (id: string, checked: boolean) => {
    setSelectedFixes((previous) => {
      const next = new Set(previous);
      if (checked) next.add(id);
      else next.delete(id);
      return next;
    });
  };

  const toggleNote = (id: string, checked: boolean) => {
    setSelectedNotes((previous) => {
      const next = new Set(previous);
      if (checked) next.add(id);
      else next.delete(id);
      return next;
    });
  };

  const toggleAllAuto = (checked: boolean) => {
    setSelectedFixes((previous) => {
      const next = new Set(previous);
      for (const id of filteredAutoIds) {
        if (checked) next.add(id);
        else next.delete(id);
      }
      return next;
    });
  };

  const runFix = async (ids: string[], marker: string) => {
    if (!ids.length || fixing || annotating || inspecting) return;
    setPendingFix(marker);
    try {
      const result = await onFix(ids);
      if (result.applied.length) {
        push(`Applied ${plural(result.applied.length, 'auto-fix', 'auto-fixes')}`, 'success');
      }
      if (result.skipped.length) {
        push(
          `${plural(result.skipped.length, 'issue')} could not be fixed automatically`,
          'info'
        );
      }
      setSelectedFixes((previous) => {
        const next = new Set(previous);
        for (const id of result.applied) next.delete(id);
        return next;
      });
    } catch (caught) {
      push(errorText(caught), 'error');
    } finally {
      setPendingFix(null);
    }
  };

  const runAnnotate = async (ids: string[], marker: string) => {
    if (!ids.length || fixing || annotating || inspecting) return;
    setPendingNote(marker);
    try {
      const result = await onAnnotate(ids);
      const createdKeys = issueKeysFromAnnotations(result.annotations);
      const noted = new Set<string>([...createdKeys, ...result.skipped]);
      if (noted.size) {
        setAnnotatedIds((previous) => {
          const next = new Set(previous);
          for (const id of noted) next.add(id);
          return next;
        });
      }
      setSelectedNotes((previous) => {
        const next = new Set(previous);
        for (const id of ids) next.delete(id);
        return next;
      });
      if (result.annotations.length) {
        push(
          `Created ${plural(result.annotations.length, 'agent annotation')}`,
          'success'
        );
      }
      if (result.skipped.length && !result.annotations.length) {
        push('Already recorded as an active annotation', 'info');
      } else if (result.skipped.length) {
        push(`${plural(result.skipped.length, 'issue')} already had an active note`, 'info');
      }
    } catch (caught) {
      push(errorText(caught), 'error');
    } finally {
      setPendingNote(null);
    }
  };

  if (!open) return null;

  const summaryChip = `${plural(counts.total, 'issue')} \u00b7 ${counts.autoFixable} auto-fixable \u00b7 ${counts.needReview} need review`;
  const visibleNotes = needReview.filter((issue) => !annotatedIds.has(issue.id));
  const queuedNotes = visibleNotes.filter((issue) => selectedNotes.has(issue.id)).length;
  const queuedFixes = autoFixable.filter((issue) => selectedFixes.has(issue.id)).length;

  return (
    <div className="fixed inset-0 z-[95] grid place-items-center p-4 sm:p-6">
      <button
        type="button"
        aria-label="Dismiss Blueprint Issues"
        tabIndex={-1}
        className="absolute inset-0 cursor-default bg-black/55 backdrop-blur-[1px]"
        onClick={requestClose}
      />
      <section
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-label="Blueprint Issues"
        data-blueprint-modal
        data-blueprint-modal-busy={busy ? 'true' : 'false'}
        className="relative flex max-h-[calc(100dvh-2rem)] w-full max-w-[760px] flex-col overflow-hidden rounded-2xl border border-line-strong bg-panel shadow-2xl"
      >
        <header className="flex shrink-0 items-start gap-3 px-5 pb-3 pt-4">
          <span className="mt-0.5 grid h-9 w-9 shrink-0 place-items-center rounded-xl border border-accent/35 bg-accent/10 text-accent">
            <ShieldAlert className="h-4 w-4" aria-hidden="true" />
          </span>
          <div className="min-w-0 flex-1">
            <div className="flex min-w-0 flex-wrap items-center gap-x-2.5 gap-y-1">
              <h2 className="text-[17px] font-semibold leading-6 text-ink">Blueprint Issues</h2>
              <span
                data-blueprint-summary
                className="inline-flex items-center rounded-full border border-accent/35 bg-accent/10 px-2 py-0.5 font-mono text-[10.5px] tabular-nums text-accent"
              >
                {summaryChip}
              </span>
            </div>
            <p className="mt-0.5 truncate text-[12px] text-muted" title={subtitle}>
              {subtitle}
            </p>
          </div>
          <div className="flex shrink-0 items-center gap-1.5">
            <button
              type="button"
              data-blueprint-recheck
              onClick={() => void onRecheck()}
              disabled={busy}
              title="Re-run the five deterministic checks"
              className="inline-flex h-7 items-center gap-1.5 rounded-lg border border-line bg-surface px-2.5 text-[12px] font-medium text-ink transition-colors hover:border-line-strong hover:bg-raised focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-55"
            >
              <RefreshCw
                className={`h-3 w-3 ${inspecting ? 'animate-spin motion-reduce:animate-none' : ''}`}
                aria-hidden="true"
              />
              Re-check
            </button>
            <IconButton
              label="Close Blueprint Issues"
              size="sm"
              disabled={busy}
              onClick={requestClose}
            >
              <X className="h-3.5 w-3.5" aria-hidden="true" />
            </IconButton>
          </div>
        </header>

        <div className="flex shrink-0 flex-wrap items-center gap-2 border-t border-line px-5 py-2">
          <div
            role="tablist"
            aria-label="Issue severity"
            className="inline-flex items-center gap-0.5 rounded-lg border border-line bg-bg p-0.5"
          >
            {FILTERS.map((entry) => {
              const active = filter === entry.id;
              const count =
                entry.id === 'all'
                  ? counts.total
                  : entry.id === 'error'
                    ? counts.errors
                    : entry.id === 'warning'
                      ? counts.warnings
                      : counts.info;
              return (
                <button
                  key={entry.id}
                  type="button"
                  role="tab"
                  data-blueprint-filter={entry.id}
                  aria-selected={active}
                  onClick={() => setFilter(entry.id)}
                  className={`inline-flex items-center gap-1 rounded-md px-2.5 py-1 text-[11.5px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                    active
                      ? 'bg-accent/15 text-accent'
                      : 'text-muted hover:bg-raised hover:text-ink'
                  }`}
                >
                  {entry.label}
                  <span className="font-mono text-[10px] tabular-nums opacity-80">({count})</span>
                </button>
              );
            })}
          </div>
          <label className="ml-auto inline-flex cursor-pointer items-center gap-1.5 text-[11.5px] text-muted">
            <input
              type="checkbox"
              data-select-all-autofix
              checked={allVisibleAutoSelected}
              disabled={!filteredAutoIds.length || fixing || annotating || inspecting}
              onChange={(event) => toggleAllAuto(event.target.checked)}
              className="h-3.5 w-3.5 accent-[rgb(var(--accent))]"
            />
            Select all auto-fixable
          </label>
        </div>

        {error ? (
          <div
            role="alert"
            data-blueprint-error
            className="mx-5 mb-1 shrink-0 rounded-lg border border-err/35 bg-err/10 px-3 py-2 text-[12px] leading-4 text-ink"
          >
            {error}
          </div>
        ) : null}

        <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-5 pb-2">
          {!inspection && inspecting ? (
            <div className="flex items-center justify-center gap-2 py-10 text-[12.5px] text-muted">
              <Loader2 className="h-3.5 w-3.5 animate-spin text-accent motion-reduce:animate-none" aria-hidden="true" />
              Running deterministic checks…
            </div>
          ) : !inspection ? (
            <div className="py-10 text-center">
              <p className="text-[13px] font-medium text-ink">No inspection loaded yet.</p>
              <p className="mt-1 text-[12px] text-muted">
                Use Re-check to run the five deterministic checks.
              </p>
            </div>
          ) : filtered.length === 0 ? (
            <div className="py-10 text-center" data-blueprint-empty>
              <p className="text-[13px] font-medium text-ink">
                {visibleIssues.length === 0
                  ? 'No Blueprint issues'
                  : `No ${filter === 'all' ? '' : filter} issues in this view`.replace('  ', ' ')}
              </p>
              <p className="mt-1 text-[12px] text-muted">
                {visibleIssues.length === 0
                  ? 'Schemas, drafts, edges and annotations agree.'
                  : 'Switch tabs to see the remaining findings.'}
              </p>
            </div>
          ) : (
            <>
              {autoFixable.length ? (
                <section data-blueprint-section="auto-fixable" className="pt-2">
                  <h3 className="flex items-center gap-2 py-2 font-mono text-[10px] font-semibold uppercase tracking-[0.12em] text-muted">
                    <span className="h-1.5 w-1.5 rounded-full bg-accent" aria-hidden="true" />
                    Auto-fixable ({autoFixable.length})
                  </h3>
                  <ul className="border-t border-line/60">
                    {autoFixable.map((issue) => (
                      <li
                        key={issue.id}
                        data-blueprint-issue={issue.id}
                        data-blueprint-issue-kind="auto"
                        className="flex items-start gap-3 border-b border-line/60 py-3 last:border-b-0"
                      >
                        <input
                          type="checkbox"
                          aria-label={`Select fix for ${issue.title}`}
                          checked={selectedFixes.has(issue.id)}
                          disabled={fixing || annotating || inspecting}
                          onChange={(event) => toggleFix(issue.id, event.target.checked)}
                          className="mt-0.5 h-3.5 w-3.5 shrink-0 accent-[rgb(var(--accent))]"
                        />
                        <div className="min-w-0 flex-1">
                          <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                            <span
                              className={`shrink-0 rounded border px-1.5 py-0.5 font-mono text-[9px] font-semibold tracking-[0.08em] ${SEVERITY_CHIP[issue.severity]}`}
                            >
                              {SEVERITY_LABEL[issue.severity]}
                            </span>
                            <span className="text-[13.5px] font-semibold leading-5 text-ink">
                              {issue.title}
                            </span>
                            <span className="min-w-0 truncate font-mono text-[11.5px] text-faint" title={issueTargetLabel(issue)}>
                              {issueTargetLabel(issue)}
                            </span>
                          </div>
                          <p className="mt-1 text-[12px] leading-[1.5] text-muted">
                            {issue.detail}
                          </p>
                        </div>
                        <button
                          type="button"
                          data-blueprint-fix={issue.id}
                          disabled={busy}
                          onClick={() => void runFix([issue.id], issue.id)}
                          className="inline-flex h-7 shrink-0 items-center gap-1 rounded-lg border border-line bg-surface px-3 text-[12px] font-medium text-ink transition-colors hover:border-accent/50 hover:text-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-50"
                        >
                          {pendingFix === issue.id ? (
                            <Loader2 className="h-3 w-3 animate-spin motion-reduce:animate-none" aria-hidden="true" />
                          ) : (
                            <Wrench className="h-3 w-3" aria-hidden="true" />
                          )}
                          Fix
                        </button>
                      </li>
                    ))}
                  </ul>
                </section>
              ) : null}

              {needReview.length ? (
                <section data-blueprint-section="needs-review" className="pt-2">
                  <h3 className="flex items-center gap-2 py-2 font-mono text-[10px] font-semibold uppercase tracking-[0.12em] text-muted">
                    <span className="h-1.5 w-1.5 rounded-full bg-accent" aria-hidden="true" />
                    Needs review / Annotation ({needReview.length})
                  </h3>
                  <ul className="border-t border-line/60">
                    {needReview.map((issue) => {
                      const annotated = annotatedIds.has(issue.id);
                      return (
                        <li
                          key={issue.id}
                          data-blueprint-issue={issue.id}
                          data-blueprint-issue-kind="review"
                          className="flex items-start gap-3 border-b border-line/60 py-3 last:border-b-0"
                        >
                          <input
                            type="checkbox"
                            aria-label={`Select annotation for ${issue.title}`}
                            checked={selectedNotes.has(issue.id)}
                            disabled={annotated || busy}
                            onChange={(event) => toggleNote(issue.id, event.target.checked)}
                            className="mt-0.5 h-3.5 w-3.5 shrink-0 accent-[rgb(var(--accent))]"
                          />
                          <div className="min-w-0 flex-1">
                            <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                              <span
                                className={`shrink-0 rounded border px-1.5 py-0.5 font-mono text-[9px] font-semibold tracking-[0.08em] ${SEVERITY_CHIP[issue.severity]}`}
                              >
                                {SEVERITY_LABEL[issue.severity]}
                              </span>
                              <span className="text-[13.5px] font-semibold leading-5 text-ink">
                                {issue.title}
                              </span>
                              <span className="min-w-0 truncate font-mono text-[11.5px] text-faint" title={issueTargetLabel(issue)}>
                                {issueTargetLabel(issue)}
                              </span>
                            </div>
                            <p className="mt-1 text-[12px] leading-[1.5] text-muted">
                              {issue.detail}
                            </p>
                          </div>
                          <div className="flex shrink-0 items-center gap-1.5">
                            {annotated ? (
                              <span
                                data-blueprint-annotated={issue.id}
                                className="inline-flex h-7 items-center gap-1 px-1.5 text-[11.5px] font-medium text-ok"
                              >
                                <Check className="h-3 w-3" aria-hidden="true" />
                                Annotation created
                              </span>
                            ) : (
                              <button
                                type="button"
                                data-blueprint-annotate={issue.id}
                                disabled={busy}
                                onClick={() => void runAnnotate([issue.id], issue.id)}
                                className="inline-flex h-7 items-center gap-1 rounded-lg border border-line bg-surface px-2.5 text-[11.5px] font-medium text-ink transition-colors hover:border-accent/50 hover:text-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-50"
                              >
                                {pendingNote === issue.id ? (
                                  <Loader2 className="h-3 w-3 animate-spin motion-reduce:animate-none" aria-hidden="true" />
                                ) : (
                                  <Plus className="h-3 w-3" aria-hidden="true" />
                                )}
                                Create Annotation
                              </button>
                            )}
                            {issue.severity === 'info' ? (
                              <button
                                type="button"
                                data-blueprint-dismiss={issue.id}
                                disabled={busy}
                                title="Hide this info row for now; nothing is marked reviewed or resolved"
                                onClick={() => {
                                  onDismissIssue(issue.id);
                                  setSelectedNotes((previous) => {
                                    const next = new Set(previous);
                                    next.delete(issue.id);
                                    return next;
                                  });
                                }}
                                className="inline-flex h-7 items-center rounded-lg border border-line bg-surface px-2.5 text-[11.5px] font-medium text-muted transition-colors hover:border-line-strong hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-50"
                              >
                                Dismiss
                              </button>
                            ) : null}
                          </div>
                        </li>
                      );
                    })}
                  </ul>
                </section>
              ) : null}
            </>
          )}
        </div>

        <footer className="flex shrink-0 flex-wrap items-center gap-2 border-t border-line bg-bg px-5 py-3">
          <span className="text-[11.5px] tabular-nums text-muted" data-blueprint-selection>
            {plural(queuedFixes, 'auto-fix', 'auto-fixes')} selected {'\u00b7'}{' '}
            {plural(queuedNotes, 'annotation')} queued
          </span>
          <button
            type="button"
            onClick={requestClose}
            disabled={busy}
            className="rounded-md px-2 py-1 text-[12px] text-muted transition-colors hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-45"
          >
            Close
          </button>
          <span className="ml-auto flex items-center gap-2">
            <button
              type="button"
              data-blueprint-create-annotations
              disabled={queuedNotes === 0 || busy}
              onClick={() =>
                void runAnnotate(
                  visibleNotes.filter((issue) => selectedNotes.has(issue.id)).map((issue) => issue.id),
                  'batch'
                )
              }
              className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-line bg-surface px-3 text-[12.5px] font-medium text-ink transition-colors hover:border-accent/50 hover:text-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-45"
            >
              {annotating ? (
                <Loader2 className="h-3 w-3 animate-spin motion-reduce:animate-none" aria-hidden="true" />
              ) : (
                <Plus className="h-3 w-3" aria-hidden="true" />
              )}
              Create Annotations ({queuedNotes})
            </button>
            <button
              type="button"
              data-blueprint-apply-fixes
              disabled={queuedFixes === 0 || busy}
              onClick={() =>
                void runFix(
                  autoFixable
                    .filter((issue) => selectedFixes.has(issue.id))
                    .map((issue) => issue.id),
                  'batch'
                )
              }
              className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-accent bg-accent px-3.5 text-[12.5px] font-semibold text-accent-ink transition-colors hover:bg-accent/90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-45"
            >
              {fixing ? (
                <Loader2 className="h-3 w-3 animate-spin motion-reduce:animate-none" aria-hidden="true" />
              ) : null}
              Apply Auto-Fixes ({queuedFixes})
            </button>
          </span>
        </footer>
      </section>
    </div>
  );
}
