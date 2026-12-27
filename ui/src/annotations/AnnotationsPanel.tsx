import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Check,
  ChevronDown,
  ChevronUp,
  Loader2,
  MessageSquare,
  Plus,
  RotateCcw,
  Send,
  XCircle,
} from 'lucide-react';
import Button from '../components/Button';
import { INPUT, LABEL, TEXTAREA } from '../components/formStyles';
import {
  createAnnotation,
  dismissAnnotation,
  fetchAnnotationDetail,
  fetchAnnotations,
  fetchDrafts,
  fetchSchemas,
  fetchTypes,
  reopenAnnotation,
  resolveAnnotation,
} from '../api';
import {
  ANNOTATION_TARGET_KINDS,
  allAnnotationsReviewPrompt,
  annotationAuthorLabel,
  annotationContextRef,
  annotationReviewPrompt,
  annotationStatusFilter,
  annotationStatusLabel,
  annotationTargetLabel,
  isActiveAnnotation,
  isAgentAnnotation,
  type Annotation,
  type AnnotationCounts,
  type AnnotationReply,
} from '../lib/annotations';
import type { DraftFnRecord, SchemaRecord, ScopeDescriptor } from '../lib/types';
import type { TypeDefinition } from '../lib/typeDefs';
import ChangeBlueprintsPanel from './ChangeBlueprintsPanel';

interface AnnotationsPanelProps {
  scope: ScopeDescriptor | null;
  onOpenSchema?: (schemaId: string) => void;
  onOpenDraft?: (draftId: string) => void;
}

type Filter = 'active' | 'resolved' | 'dismissed' | 'all';

const EMPTY_COUNTS: AnnotationCounts = {
  open: 0,
  stale: 0,
  inProgress: 0,
  resolved: 0,
  dismissed: 0,
  active: 0,
};

const FILTERS: { id: Filter; label: string }[] = [
  { id: 'active', label: 'Open & stale' },
  { id: 'resolved', label: 'Resolved' },
  { id: 'dismissed', label: 'Dismissed' },
  { id: 'all', label: 'All' },
];

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** Goal workspace Annotations tab: user-owned annotations, replies and review handoff. */
export default function AnnotationsPanel({
  scope,
  onOpenSchema,
  onOpenDraft,
}: AnnotationsPanelProps) {
  const [filter, setFilter] = useState<Filter>('active');
  const [annotations, setAnnotations] = useState<Annotation[]>([]);
  const [counts, setCounts] = useState<AnnotationCounts>(EMPTY_COUNTS);
  const [schemas, setSchemas] = useState<SchemaRecord[]>([]);
  const [drafts, setDrafts] = useState<DraftFnRecord[]>([]);
  const [types, setTypes] = useState<TypeDefinition[]>([]);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [expandedId, setExpandedId] = useState<string | null>(null);
  const [replies, setReplies] = useState<Record<string, AnnotationReply[]>>({});
  const [loadingRepliesFor, setLoadingRepliesFor] = useState<string | null>(null);
  const [formOpen, setFormOpen] = useState(false);
  const [targetKind, setTargetKind] = useState<string>('schema');
  const [targetId, setTargetId] = useState('');
  const [targetName, setTargetName] = useState('');
  const [title, setTitle] = useState('');
  const [body, setBody] = useState('');

  const load = useCallback(async () => {
    if (!scope || scope.compatibility) return;
    setLoading(true);
    setError(null);
    try {
      const result = await fetchAnnotations(scope, annotationStatusFilter(filter));
      setAnnotations(result.annotations);
      setCounts(result.counts);
    } catch (caught) {
      setError(errorText(caught));
    } finally {
      setLoading(false);
    }
  }, [scope, filter]);

  const loadTargets = useCallback(async () => {
    if (!scope || scope.compatibility) return;
    try {
      const [schemaList, draftList, typeList] = await Promise.all([
        fetchSchemas(scope),
        fetchDrafts(scope),
        fetchTypes(scope),
      ]);
      setSchemas(schemaList);
      setDrafts(draftList);
      setTypes(typeList);
    } catch {
      // Target suggestions are optional; free-text target ids still work.
    }
  }, [scope]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    void loadTargets();
  }, [loadTargets]);

  const targets = useMemo(() => {
    if (targetKind === 'schema') {
      return schemas.map((schema) => ({ id: schema.id, name: schema.name }));
    }
    if (targetKind === 'draft') {
      return drafts.map((draft) => ({ id: draft.id, name: draft.name }));
    }
    if (targetKind === 'type') {
      return types.map((definition) => ({ id: definition.id, name: definition.name }));
    }
    return [];
  }, [targetKind, schemas, drafts, types]);

  const announce = () => {
    window.dispatchEvent(new CustomEvent('fnscope:context-library-changed'));
  };

  const resetForm = () => {
    setTargetKind('schema');
    setTargetId('');
    setTargetName('');
    setTitle('');
    setBody('');
  };

  const chooseTarget = (id: string) => {
    setTargetId(id);
    const found = targets.find((entry) => entry.id === id);
    setTargetName(found?.name ?? '');
  };

  const save = async () => {
    if (!scope || busy) return;
    if (!title.trim() || !body.trim() || !targetKind.trim() || !targetId.trim()) {
      setError('Target kind, target, title and details are required.');
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await createAnnotation(scope, {
        targetKind: targetKind.trim(),
        targetId: targetId.trim(),
        ...(targetName.trim() ? { targetName: targetName.trim() } : {}),
        title: title.trim(),
        body: body.trim(),
      });
      setFormOpen(false);
      resetForm();
      await load();
      announce();
    } catch (caught) {
      setError(errorText(caught));
    } finally {
      setBusy(false);
    }
  };

  const toggleExpand = async (annotation: Annotation) => {
    if (expandedId === annotation.id) {
      setExpandedId(null);
      return;
    }
    setExpandedId(annotation.id);
    if (!scope || replies[annotation.id]) return;
    setLoadingRepliesFor(annotation.id);
    try {
      const detail = await fetchAnnotationDetail(scope, annotation.id);
      setReplies((current) => ({ ...current, [annotation.id]: detail.replies }));
    } catch (caught) {
      setError(errorText(caught));
    } finally {
      setLoadingRepliesFor((current) => (current === annotation.id ? null : current));
    }
  };

  const changeStatus = async (
    annotation: Annotation,
    action: 'resolve' | 'dismiss' | 'reopen'
  ) => {
    if (!scope || busy) return;
    setBusy(true);
    setError(null);
    try {
      if (action === 'resolve') await resolveAnnotation(scope, annotation.id);
      else if (action === 'dismiss') await dismissAnnotation(scope, annotation.id);
      else await reopenAnnotation(scope, annotation.id);
      await load();
      announce();
    } catch (caught) {
      setError(errorText(caught));
    } finally {
      setBusy(false);
    }
  };

  const sendToAssistant = (annotation: Annotation | null) => {
    const prompt = annotation
      ? annotationReviewPrompt(annotation)
      : allAnnotationsReviewPrompt(counts);
    window.dispatchEvent(
      new CustomEvent('fnscope:annotation-to-assistant', {
        detail: { ref: annotationContextRef(annotation), prompt },
      })
    );
  };

  const activeTotal = counts.open + counts.stale + counts.inProgress;

  return (
    <div
      role="tabpanel"
      id="fnscope-goal-panel-annotations"
      aria-labelledby="fnscope-goal-tab-annotations"
      className="space-y-4"
    >
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div>
          <h3 className="text-[15px] font-semibold text-ink">Annotations</h3>
          <p className="mt-1 max-w-[680px] text-[12.5px] leading-5 text-muted">
            Annotations are user intent attached to schemas, drafts, functions or types. Agents may
            reply with planned proposals and create their own notes, and may move only their own
            notes between open and in progress; only a verified Change Blueprint apply or your
            explicit click can resolve or dismiss one. Resolved annotations stay as filterable
            history.
          </p>
          <p className="mt-1 font-mono text-[11px] text-faint">
            Open {counts.open} · In progress {counts.inProgress} · Stale {counts.stale} · Resolved{' '}
            {counts.resolved} · Dismissed {counts.dismissed}
          </p>
        </div>
        <div className="flex flex-wrap gap-2">
          <Button
            size="sm"
            disabled={activeTotal === 0 || busy}
            onClick={() => sendToAssistant(null)}
          >
            <Send className="h-3.5 w-3.5" aria-hidden="true" />
            Send all open to assistant
          </Button>
          <Button
            variant="primary"
            size="sm"
            disabled={busy || loading}
            onClick={() => {
              resetForm();
              setFormOpen(true);
            }}
          >
            <Plus className="h-3.5 w-3.5" aria-hidden="true" />
            Add annotation
          </Button>
        </div>
      </div>

      {error ? (
        <div
          role="alert"
          className="flex items-start gap-2.5 rounded-lg border border-err/35 bg-err/10 px-3.5 py-2.5 text-[13px] leading-5 text-ink"
        >
          <XCircle className="mt-0.5 h-4 w-4 shrink-0 text-err" aria-hidden="true" />
          <span className="whitespace-pre-wrap">{error}</span>
        </div>
      ) : null}

      <div className="flex flex-wrap items-center gap-2" role="group" aria-label="Annotation filters">
        {FILTERS.map((entry) => (
          <button
            key={entry.id}
            type="button"
            aria-pressed={filter === entry.id}
            onClick={() => setFilter(entry.id)}
            className={`rounded-full border px-3 py-1.5 text-[12px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
              filter === entry.id
                ? 'border-accent/40 bg-accent/10 text-accent'
                : 'border-line bg-bg text-muted hover:border-line-strong hover:text-ink'
            }`}
          >
            {entry.label}
          </button>
        ))}
        {loading ? (
          <span className="flex items-center gap-1.5 text-[12px] text-muted">
            <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
            Loading
          </span>
        ) : null}
      </div>

      {formOpen ? (
        <section className="rounded-xl border border-line bg-bg p-5">
          <h4 className="text-[14px] font-semibold text-ink">New annotation</h4>
          <div className="mt-4 grid gap-4">
            <div className="grid gap-4 sm:grid-cols-[170px_1fr_1fr]">
              <div>
                <label htmlFor="fnscope-annotation-kind" className={LABEL}>
                  Target kind
                </label>
                <select
                  id="fnscope-annotation-kind"
                  value={targetKind}
                  onChange={(event) => {
                    setTargetKind(event.target.value);
                    setTargetId('');
                    setTargetName('');
                  }}
                  className={`${INPUT} h-10 text-[13.5px]`}
                >
                  {ANNOTATION_TARGET_KINDS.map((kind) => (
                    <option key={kind} value={kind}>
                      {kind}
                    </option>
                  ))}
                </select>
              </div>
              <div>
                <label htmlFor="fnscope-annotation-target" className={LABEL}>
                  Target
                </label>
                <input
                  id="fnscope-annotation-target"
                  type="text"
                  list="fnscope-annotation-targets"
                  value={targetId}
                  onChange={(event) => chooseTarget(event.target.value)}
                  placeholder={
                    targetKind === 'function' ? 'fn id' : `${targetKind} id`
                  }
                  className={`${INPUT} h-10 font-mono text-[12.5px]`}
                />
                <datalist id="fnscope-annotation-targets">
                  {targets.map((entry) => (
                    <option key={entry.id} value={entry.id}>
                      {entry.name}
                    </option>
                  ))}
                </datalist>
              </div>
              <div>
                <label htmlFor="fnscope-annotation-target-name" className={LABEL}>
                  Target name (optional)
                </label>
                <input
                  id="fnscope-annotation-target-name"
                  type="text"
                  value={targetName}
                  onChange={(event) => setTargetName(event.target.value)}
                  placeholder="Room"
                  className={`${INPUT} h-10 text-[13.5px]`}
                />
              </div>
            </div>
            <div>
              <label htmlFor="fnscope-annotation-title" className={LABEL}>
                Title
              </label>
              <input
                id="fnscope-annotation-title"
                type="text"
                value={title}
                onChange={(event) => setTitle(event.target.value)}
                placeholder="Add a status index to Room"
                className={`${INPUT} h-10 text-[13.5px]`}
              />
            </div>
            <div>
              <label htmlFor="fnscope-annotation-body" className={LABEL}>
                Details
              </label>
              <textarea
                id="fnscope-annotation-body"
                rows={3}
                value={body}
                onChange={(event) => setBody(event.target.value)}
                placeholder="Explain the gap or change you want reviewed."
                className={`${TEXTAREA} text-[13px] leading-5`}
              />
            </div>
            <div className="flex flex-wrap items-center gap-2 border-t border-line/70 pt-4">
              <Button variant="primary" size="md" disabled={busy} onClick={() => void save()}>
                Add annotation
              </Button>
              <Button
                size="md"
                disabled={busy}
                onClick={() => {
                  setFormOpen(false);
                  resetForm();
                  setError(null);
                }}
              >
                Cancel
              </Button>
            </div>
          </div>
        </section>
      ) : null}

      {annotations.length === 0 && !loading ? (
        <p className="rounded-xl border border-dashed border-line px-4 py-6 text-center text-[12.5px] text-muted">
          {filter === 'active'
            ? 'No open or stale annotations. Resolved and dismissed history stays under its filters.'
            : 'No annotations in this filter yet.'}
        </p>
      ) : (
        <div className="space-y-2.5">
          {annotations.map((annotation) => {
            const active = isActiveAnnotation(annotation);
            const open = expandedId === annotation.id;
            const annotationReplies = replies[annotation.id] ?? [];
            return (
              <section
                key={annotation.id}
                data-annotation-id={annotation.id}
                className="overflow-hidden rounded-xl border border-line bg-bg"
              >
                <div className="flex items-start gap-2">
                  <button
                    type="button"
                    aria-expanded={open}
                    onClick={() => void toggleExpand(annotation)}
                    className="flex min-w-0 flex-1 items-start justify-between gap-3 px-4 py-3 text-left transition-colors hover:bg-raised/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-accent/50"
                  >
                    <span className="min-w-0">
                      <span className="flex flex-wrap items-center gap-2">
                        <span className="font-medium text-ink">{annotation.title}</span>
                        <span
                          className={`rounded border px-1.5 py-0.5 text-[10px] uppercase tracking-[0.04em] ${
                            annotation.status === 'open'
                              ? 'border-accent/30 bg-accent/10 text-accent'
                              : annotation.status === 'in_progress'
                                ? 'border-accent/50 bg-accent/15 text-accent'
                                : annotation.status === 'stale'
                                  ? 'border-warn/35 bg-warn/10 text-warn'
                                  : annotation.status === 'resolved'
                                    ? 'border-ok/35 bg-ok/10 text-ok'
                                    : 'border-line bg-surface text-muted'
                          }`}
                        >
                          {annotationStatusLabel(annotation.status)}
                        </span>
                        {isAgentAnnotation(annotation) ? (
                          <span
                            className="rounded border border-line-strong bg-raised px-1.5 py-0.5 text-[10px] font-medium text-muted"
                            title="Created by the assistant; only you can resolve or dismiss it"
                          >
                            {annotationAuthorLabel(annotation.author)}
                          </span>
                        ) : null}
                        <span className="font-mono text-[10.5px] text-faint">
                          {annotation.targetKind} · {annotation.targetName || annotation.targetId}
                        </span>
                      </span>
                      <span className="mt-0.5 block truncate font-mono text-[9.5px] text-faint">
                        {annotation.id}
                      </span>
                      <span className="mt-1 block truncate text-[12px] text-muted">
                        {annotation.body}
                      </span>
                    </span>
                    <span className="mt-0.5 shrink-0 text-faint">
                      {open ? (
                        <ChevronUp className="h-4 w-4" aria-hidden="true" />
                      ) : (
                        <ChevronDown className="h-4 w-4" aria-hidden="true" />
                      )}
                    </span>
                  </button>
                </div>
                {open ? (
                  <div className="border-t border-line/70 px-4 py-3">
                    <p className="whitespace-pre-wrap text-[13px] leading-5 text-muted">
                      {annotation.body}
                    </p>
                    <p className="mt-1.5 font-mono text-[11px] text-faint">
                      target: {annotationTargetLabel(annotation)}
                      {annotation.resolvedBy ? ` · resolved by ${annotation.resolvedBy}` : ''}
                      {annotation.changeId ? ` · change ${annotation.changeId}` : ''}
                    </p>
                    <div className="mt-3 space-y-1.5">
                      <p className="flex items-center gap-1.5 text-[11.5px] font-medium text-ink">
                        <MessageSquare className="h-3.5 w-3.5 text-faint" aria-hidden="true" />
                        Replies &amp; planned proposals
                      </p>
                      {loadingRepliesFor === annotation.id ? (
                        <p className="text-[12px] text-muted">Loading replies…</p>
                      ) : annotationReplies.length === 0 ? (
                        <p className="text-[12px] text-muted">No replies yet.</p>
                      ) : (
                        annotationReplies.map((reply) => (
                          <div
                            key={reply.id}
                            className="rounded-lg border border-line/70 bg-surface px-3 py-2 text-[12px] leading-5"
                          >
                            <div className="mb-0.5 flex flex-wrap items-center gap-2 text-[10.5px] text-faint">
                              <span className="font-medium uppercase tracking-[0.04em] text-muted">
                                {reply.author}
                              </span>
                              <span
                                className={reply.status === 'planned' ? 'text-accent' : ''}
                              >
                                {reply.status}
                              </span>
                            </div>
                            <p className="whitespace-pre-wrap text-ink">{reply.body}</p>
                          </div>
                        ))
                      )}
                    </div>
                    <div className="mt-3 flex flex-wrap items-center gap-2">
                      <Button
                        size="sm"
                        disabled={busy}
                        onClick={() => sendToAssistant(annotation)}
                      >
                        <Send className="h-3.5 w-3.5" aria-hidden="true" />
                        Send to assistant
                      </Button>
                      {active ? (
                        <>
                          <Button
                            size="sm"
                            disabled={busy}
                            onClick={() => void changeStatus(annotation, 'resolve')}
                          >
                            <Check className="h-3.5 w-3.5" aria-hidden="true" />
                            Resolve
                          </Button>
                          <Button
                            size="sm"
                            disabled={busy}
                            onClick={() => void changeStatus(annotation, 'dismiss')}
                          >
                            <XCircle className="h-3.5 w-3.5" aria-hidden="true" />
                            Dismiss
                          </Button>
                        </>
                      ) : (
                        <Button
                          size="sm"
                          disabled={busy}
                          onClick={() => void changeStatus(annotation, 'reopen')}
                        >
                          <RotateCcw className="h-3.5 w-3.5" aria-hidden="true" />
                          Reopen
                        </Button>
                      )}
                      {annotation.targetKind === 'schema' && annotation.targetId && onOpenSchema ? (
                        <Button size="sm" onClick={() => onOpenSchema(annotation.targetId)}>
                          Open Schema
                        </Button>
                      ) : null}
                      {annotation.targetKind === 'draft' && annotation.targetId && onOpenDraft ? (
                        <Button size="sm" onClick={() => onOpenDraft(annotation.targetId)}>
                          Open Draft
                        </Button>
                      ) : null}
                    </div>
                  </div>
                ) : null}
              </section>
            );
          })}
        </div>
      )}
      <ChangeBlueprintsPanel
        scope={scope}
        annotations={annotations.filter(isActiveAnnotation)}
        onChanged={() => void load()}
      />
    </div>
  );
}
