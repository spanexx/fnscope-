import React, {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { createPortal } from 'react-dom';
import { Check, Loader2, MessageSquarePlus, Send, X, XCircle } from 'lucide-react';
import {
  createAnnotation,
  dismissAnnotation,
  fetchAnnotations,
  resolveAnnotation,
} from '../api';
import {
  annotationAuthorLabel,
  annotationContextRef,
  annotationReviewPrompt,
  annotationStatusLabel,
  isActiveAnnotation,
  isAgentAnnotation,
  type Annotation,
  type AnnotationCounts,
} from '../lib/annotations';
import type { ScopeDescriptor } from '../lib/types';

/** Kind of element that can carry an annotation directly in a view. */
export type AnnotationTargetKind = 'schema' | 'draft' | 'function' | 'type';

/** One element currently asking for an annotation. */
export interface AnnotationTarget {
  kind: AnnotationTargetKind;
  id: string;
  name?: string;
}

interface ComposerState {
  target: AnnotationTarget;
  anchor: { left: number; top: number; bottom: number; right: number };
}

interface AnnotationsRuntime {
  scope: ScopeDescriptor | null;
  annotations: Annotation[];
  counts: AnnotationCounts;
  loading: boolean;
  refresh(): Promise<void>;
  forTarget(kind: AnnotationTargetKind, targetId: string): Annotation[];
  activeCount(kind: AnnotationTargetKind, targetId: string): number;
  composerTarget: AnnotationTarget | null;
  openComposer(target: AnnotationTarget, anchor: DOMRect): void;
  closeComposer(): void;
}

const EMPTY_COUNTS: AnnotationCounts = {
  open: 0,
  stale: 0,
  inProgress: 0,
  resolved: 0,
  dismissed: 0,
  active: 0,
};
const AnnotationsContext = createContext<AnnotationsRuntime | null>(null);

/** Access the shared in-view annotation state; throws only outside the provider. */
export function useAnnotations(): AnnotationsRuntime {
  const value = useContext(AnnotationsContext);
  if (!value) throw new Error('useAnnotations must be used inside AnnotationsProvider');
  return value;
}

/** Optional variant for leaf components that may render outside the provider in tests. */
export function useOptionalAnnotations(): AnnotationsRuntime | null {
  return useContext(AnnotationsContext);
}

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function kindLabel(kind: AnnotationTargetKind): string {
  switch (kind) {
    case 'schema':
      return 'schema';
    case 'draft':
      return 'draft';
    case 'function':
      return 'function';
    case 'type':
      return 'model';
  }
}

/**
 * Shared annotation state for in-view annotate buttons. One lightweight popover
 * creates annotations directly on a function, schema, draft or model and lists
 * active annotations for that same element; the Goal workspace remains the overview.
 */
export function AnnotationsProvider({
  scope,
  children,
}: {
  scope: ScopeDescriptor | null;
  children: React.ReactNode;
}) {
  const [annotations, setAnnotations] = useState<Annotation[]>([]);
  const [counts, setCounts] = useState<AnnotationCounts>(EMPTY_COUNTS);
  const [loading, setLoading] = useState(false);
  const [composer, setComposer] = useState<ComposerState | null>(null);
  const [note, setNote] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const popoverRef = useRef<HTMLElement>(null);
  const noteRef = useRef<HTMLTextAreaElement>(null);

  const refresh = useCallback(async () => {
    if (!scope || scope.compatibility) {
      setAnnotations([]);
      setCounts(EMPTY_COUNTS);
      return;
    }
    setLoading(true);
    try {
      const result = await fetchAnnotations(scope, 'all');
      setAnnotations(result.annotations);
      setCounts(result.counts);
    } catch {
      // In-view annotation metadata is optional; never block the canvas on it.
    } finally {
      setLoading(false);
    }
  }, [scope]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  useEffect(() => {
    const onLibraryChanged = () => void refresh();
    window.addEventListener('fnscope:context-library-changed', onLibraryChanged);
    return () => window.removeEventListener('fnscope:context-library-changed', onLibraryChanged);
  }, [refresh]);

  useEffect(() => {
    if (!scope || scope.compatibility) setComposer(null);
  }, [scope?.id, scope?.compatibility]);

  const closeComposer = useCallback(() => {
    setComposer(null);
    setError(null);
  }, []);

  const openComposer = useCallback((target: AnnotationTarget, anchor: DOMRect) => {
    setComposer({
      target,
      anchor: { left: anchor.left, top: anchor.top, bottom: anchor.bottom, right: anchor.right },
    });
    setNote('');
    setError(null);
  }, []);

  useEffect(() => {
    if (!composer) return;
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as Element | null;
      if (!target) return;
      if (popoverRef.current?.contains(target)) return;
      if (target.closest('[data-annotate-target]')) return;
      setComposer(null);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') setComposer(null);
    };
    window.addEventListener('pointerdown', onPointerDown, true);
    window.addEventListener('keydown', onKeyDown);
    const frame = window.requestAnimationFrame(() => noteRef.current?.focus());
    return () => {
      window.removeEventListener('pointerdown', onPointerDown, true);
      window.removeEventListener('keydown', onKeyDown);
      window.cancelAnimationFrame(frame);
    };
  }, [composer]);

  const forTarget = useCallback(
    (kind: AnnotationTargetKind, targetId: string) =>
      annotations.filter(
        (entry) => entry.targetKind === kind && entry.targetId === targetId
      ),
    [annotations]
  );

  const activeCount = useCallback(
    (kind: AnnotationTargetKind, targetId: string) =>
      annotations.filter(
        (entry) =>
          entry.targetKind === kind && entry.targetId === targetId && isActiveAnnotation(entry)
      ).length,
    [annotations]
  );

  const save = async () => {
    if (!scope || !composer || busy) return;
    const body = note.trim();
    if (!body) {
      setError('Write a short note first.');
      return;
    }
    const firstLine = body.split(/\r?\n/).find((line) => line.trim())?.trim() ?? body;
    const title = firstLine.length > 72 ? `${firstLine.slice(0, 71)}…` : firstLine;
    setBusy(true);
    setError(null);
    try {
      await createAnnotation(scope, {
        targetKind: composer.target.kind,
        targetId: composer.target.id,
        ...(composer.target.name ? { targetName: composer.target.name } : {}),
        title,
        body,
      });
      setNote('');
      await refresh();
      window.dispatchEvent(new CustomEvent('fnscope:context-library-changed'));
    } catch (caught) {
      setError(errorText(caught));
    } finally {
      setBusy(false);
    }
  };

  /** Attach the annotation chip + prompt and open the assistant drawer. */
  const sendToAssistant = (annotation: Annotation) => {
    setComposer(null);
    setError(null);
    window.dispatchEvent(
      new CustomEvent('fnscope:annotation-to-assistant', {
        detail: {
          ref: annotationContextRef(annotation),
          prompt: annotationReviewPrompt(annotation),
        },
      })
    );
  };

  const changeStatus = async (annotation: Annotation, action: 'resolve' | 'dismiss') => {
    if (!scope || busy) return;
    setBusy(true);
    setError(null);
    try {
      if (action === 'resolve') await resolveAnnotation(scope, annotation.id);
      else await dismissAnnotation(scope, annotation.id);
      await refresh();
      window.dispatchEvent(new CustomEvent('fnscope:context-library-changed'));
    } catch (caught) {
      setError(errorText(caught));
    } finally {
      setBusy(false);
    }
  };

  const value = useMemo<AnnotationsRuntime>(
    () => ({
      scope,
      annotations,
      counts,
      loading,
      refresh,
      forTarget,
      activeCount,
      composerTarget: composer?.target ?? null,
      openComposer,
      closeComposer,
    }),
    [
      scope,
      annotations,
      counts,
      loading,
      refresh,
      forTarget,
      activeCount,
      composer?.target,
      openComposer,
      closeComposer,
    ]
  );

  const target = composer?.target ?? null;
  const targetAnnotations = target
    ? annotations
        .filter((entry) => entry.targetKind === target.kind && entry.targetId === target.id)
        .sort((left, right) => Number(isActiveAnnotation(right)) - Number(isActiveAnnotation(left)))
    : [];
  const activeTarget = targetAnnotations.filter(isActiveAnnotation);
  const resolvedTarget = targetAnnotations.length - activeTarget.length;
  const viewportWidth = typeof window === 'undefined' ? 1024 : window.innerWidth;
  const viewportHeight = typeof window === 'undefined' ? 768 : window.innerHeight;
  const popoverWidth = Math.min(332, viewportWidth - 16);
  const left = composer
    ? Math.min(Math.max(8, composer.anchor.left), Math.max(8, viewportWidth - popoverWidth - 8))
    : 0;
  const estimatedHeight = 340;
  const top = composer
    ? composer.anchor.bottom + 8 + estimatedHeight > viewportHeight
      ? Math.max(8, composer.anchor.top - estimatedHeight - 8)
      : composer.anchor.bottom + 8
    : 0;

  const popover =
    composer && target ? (
      <section
        ref={popoverRef}
        data-annotation-popover
        data-annotation-target={`${target.kind}:${target.id}`}
        role="dialog"
        aria-label={`Annotate ${kindLabel(target.kind)} ${target.name || target.id}`}
        className="fixed overflow-hidden rounded-xl border border-line-strong bg-surface shadow-2xl"
        style={{ left, top, width: popoverWidth, zIndex: 85 }}
      >
        <header className="flex items-start justify-between gap-2 border-b border-line bg-bg px-3 py-2.5">
          <div className="min-w-0">
            <p className="font-mono text-[9.5px] uppercase tracking-[0.1em] text-faint">
              Annotate {kindLabel(target.kind)}
            </p>
            <p className="truncate text-[13px] font-semibold text-ink" title={target.name || target.id}>
              {target.name || target.id}
            </p>
          </div>
          <button
            type="button"
            aria-label="Close annotation popover"
            onClick={closeComposer}
            className="grid h-6 w-6 shrink-0 place-items-center rounded-md text-muted hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            <X className="h-3.5 w-3.5" aria-hidden="true" />
          </button>
        </header>
        <div className="max-h-[min(60vh,420px)] space-y-3 overflow-y-auto p-3">
          {activeTarget.length || resolvedTarget > 0 ? (
            <div className="space-y-1.5">
              <div className="flex items-center justify-between gap-2">
                <span className="font-mono text-[10px] uppercase tracking-[0.08em] text-faint">
                  On this {kindLabel(target.kind)} · {activeTarget.length} active
                  {resolvedTarget > 0 ? ` · ${resolvedTarget} history` : ''}
                </span>
              </div>
              {activeTarget.slice(0, 4).map((annotation) => (
                <div
                  key={annotation.id}
                  data-annotation-id={annotation.id}
                  className="rounded-lg border border-line bg-bg px-2.5 py-2"
                >
                  <div className="flex items-start gap-1.5">
                    <span className="min-w-0 flex-1">
                      <span className="block truncate text-[12px] font-medium text-ink">
                        {annotation.title}
                      </span>
                      <span className="mt-0.5 block text-[11px] leading-4 text-muted line-clamp-2">
                        {annotation.body}
                      </span>
                    </span>
                    <span className="flex shrink-0 flex-col items-end gap-1">
                      <span
                        className={`rounded border px-1 py-0.5 text-[9px] uppercase tracking-[0.04em] ${
                          annotation.status === 'in_progress'
                            ? 'border-accent/50 bg-accent/15 text-accent'
                            : annotation.status === 'stale'
                              ? 'border-warn/35 bg-warn/10 text-warn'
                              : 'border-accent/30 bg-accent/10 text-accent'
                        }`}
                      >
                        {annotationStatusLabel(annotation.status)}
                      </span>
                      {isAgentAnnotation(annotation) ? (
                        <span
                          className="rounded border border-line-strong bg-raised px-1 py-0.5 text-[9px] font-medium text-muted"
                          title="Created by the assistant; only you can resolve or dismiss it"
                        >
                          {annotationAuthorLabel(annotation.author)}
                        </span>
                      ) : null}
                    </span>
                  </div>
                  <span className="mt-0.5 block truncate font-mono text-[9.5px] text-faint" title={annotation.id}>
                    {annotation.id}
                  </span>
                  <div className="mt-1.5 flex flex-wrap items-center gap-1.5">
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => sendToAssistant(annotation)}
                      className="inline-flex items-center gap-1 rounded border border-accent/35 bg-accent/10 px-1.5 py-0.5 text-[10.5px] font-medium text-accent hover:bg-accent/20 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50 disabled:opacity-50"
                    >
                      <Send className="h-3 w-3" aria-hidden="true" />
                      Send to assistant
                    </button>
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => void changeStatus(annotation, 'resolve')}
                      className="inline-flex items-center gap-1 rounded border border-line px-1.5 py-0.5 text-[10.5px] text-muted hover:border-ok/40 hover:bg-ok/10 hover:text-ok focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50 disabled:opacity-50"
                    >
                      <Check className="h-3 w-3" aria-hidden="true" />
                      Resolve
                    </button>
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => void changeStatus(annotation, 'dismiss')}
                      className="inline-flex items-center gap-1 rounded border border-line px-1.5 py-0.5 text-[10.5px] text-muted hover:border-err/40 hover:bg-err/10 hover:text-err focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50 disabled:opacity-50"
                    >
                      <XCircle className="h-3 w-3" aria-hidden="true" />
                      Dismiss
                    </button>
                  </div>
                </div>
              ))}
              {activeTarget.length > 4 ? (
                <p className="text-[11px] text-faint">+{activeTarget.length - 4} more active annotations</p>
              ) : null}
            </div>
          ) : (
            <p className="text-[11.5px] text-muted">
              No annotations on this {kindLabel(target.kind)} yet. Add one here and it appears
              on the element and in the Annotations overview.
            </p>
          )}

          <div>
            <label
              htmlFor="fnscope-inline-annotation-note"
              className="mb-1 block font-mono text-[10px] uppercase tracking-[0.08em] text-faint"
            >
              New annotation
            </label>
            <textarea
              id="fnscope-inline-annotation-note"
              ref={noteRef}
              rows={3}
              value={note}
              onChange={(event) => setNote(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === 'Enter' && (event.metaKey || event.ctrlKey)) {
                  event.preventDefault();
                  void save();
                }
              }}
              placeholder={`What should change on this ${kindLabel(target.kind)}?`}
              className="block w-full resize-y rounded-lg border border-line bg-bg px-2.5 py-2 text-[12.5px] leading-5 text-ink placeholder:text-faint focus-visible:border-accent/60 focus-visible:outline-none"
            />
            {error ? (
              <p role="alert" className="mt-1 text-[11.5px] leading-4 text-err">
                {error}
              </p>
            ) : null}
            <div className="mt-1.5 flex items-center gap-2">
              <button
                type="button"
                disabled={busy || !note.trim()}
                onClick={() => void save()}
                className="inline-flex items-center gap-1.5 rounded-lg border border-accent bg-accent px-2.5 py-1.5 text-[12px] font-medium text-accent-ink hover:bg-accent/90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:border-line disabled:bg-raised disabled:text-faint"
              >
                {busy ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
                ) : (
                  <MessageSquarePlus className="h-3.5 w-3.5" aria-hidden="true" />
                )}
                Add annotation
              </button>
              <button
                type="button"
                onClick={() => {
                  closeComposer();
                  window.dispatchEvent(new CustomEvent('fnscope:open-annotations'));
                }}
                className="ml-auto inline-flex items-center gap-1 rounded-md px-1.5 py-1 text-[11.5px] text-muted hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
              >
                <Send className="h-3 w-3" aria-hidden="true" />
                Annotations overview
              </button>
            </div>
            <p className="mt-1 text-[10px] text-faint">
              Saved as open on this {kindLabel(target.kind)} · users resolve, never agents.
            </p>
          </div>
        </div>
      </section>
    ) : null;

  return (
    <AnnotationsContext.Provider value={value}>
      {children}
      {typeof document !== 'undefined' && popover
        ? createPortal(popover, document.body)
        : null}
    </AnnotationsContext.Provider>
  );
}

interface AnnotateTargetButtonProps {
  targetKind: AnnotationTargetKind;
  targetId: string;
  targetName?: string;
  /** Show the word Annotate beside the icon (used in wider headers and cards). */
  showLabel?: boolean;
  /** Accessible name override; defaults to `Annotate <name>`. */
  label?: string;
  className?: string;
}

/**
 * Inline annotate trigger placed directly on a function, schema, draft or model.
 * It stops pointer/click bubbling so dragging or selecting the host card never fires.
 */
export function AnnotateTargetButton({
  targetKind,
  targetId,
  targetName,
  showLabel = false,
  label,
  className = '',
}: AnnotateTargetButtonProps) {
  const runtime = useOptionalAnnotations();
  const buttonRef = useRef<HTMLButtonElement>(null);
  if (!runtime) return null;
  const count = runtime.activeCount(targetKind, targetId);
  const isOpen =
    runtime.composerTarget?.kind === targetKind && runtime.composerTarget?.id === targetId;
  const display = targetName || targetId;
  const aria = label ?? `Annotate ${targetKind === 'type' ? 'model' : targetKind} ${display}`;
  return (
    <button
      ref={buttonRef}
      type="button"
      data-annotate-target
      data-annotate-kind={targetKind}
      data-annotate-id={targetId}
      aria-label={aria}
      aria-pressed={isOpen ? true : undefined}
      title={`${aria}${count > 0 ? ` · ${count} active annotation${count === 1 ? '' : 's'}` : ''}`}
      onPointerDown={(event) => event.stopPropagation()}
      onMouseDown={(event) => event.stopPropagation()}
      onDoubleClick={(event) => event.stopPropagation()}
      onClick={(event) => {
        event.preventDefault();
        event.stopPropagation();
        if (isOpen) {
          runtime.closeComposer();
          return;
        }
        const rect = buttonRef.current?.getBoundingClientRect();
        if (rect) runtime.openComposer({ kind: targetKind, id: targetId, name: targetName }, rect);
      }}
      className={`inline-flex h-6 items-center gap-1 rounded-md border px-1.5 text-[10.5px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
        isOpen || count > 0
          ? 'border-accent/40 bg-accent/10 text-accent'
          : 'border-line/70 bg-surface/80 text-muted hover:border-accent/40 hover:text-accent'
      } ${className}`}
    >
      <MessageSquarePlus className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
      {showLabel ? <span className="truncate">Annotate</span> : null}
      {count > 0 ? (
        <span
          data-annotate-count
          className="grid h-4 min-w-4 place-items-center rounded-full bg-accent px-1 font-mono text-[9px] leading-none text-accent-ink"
        >
          {count}
        </span>
      ) : null}
    </button>
  );
}
