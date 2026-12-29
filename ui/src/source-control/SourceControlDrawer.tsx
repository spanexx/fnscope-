import React, { useEffect, useMemo, useState } from 'react';
import {
  Box,
  Database,
  FileCode2,
  FileText,
  Flag,
  Loader2,
  MessageSquare,
  Sparkles,
  X,
} from 'lucide-react';
import type { ScopeDescriptor, SourceControlResponse } from '../types/index';
import DiffViewer from './DiffViewer';
import { useDrawerResize } from './useDrawerResize';
import {
  historyRows,
  initialSelection,
  sourceControlModel,
  type ChangedArtifactRow,
  type SourceControlFocus,
  type SourceControlSelection,
} from './sourceControlModel';

interface SourceControlDrawerProps {
  open: boolean;
  scope: ScopeDescriptor | null;
  data: SourceControlResponse;
  loading?: boolean;
  error?: string | null;
  focus?: SourceControlFocus | null;
  onClose: () => void;
  onReview?: (id: string) => void;
  onReviewFile?: (functionIds: string[]) => void;
}

const BADGE_CLASS: Record<string, string> = {
  A: 'bg-ok/15 text-ok border-ok/40',
  M: 'bg-accent/15 text-accent border-accent/40',
  D: 'bg-err/15 text-err border-err/40',
};

function iconForKind(kind: string) {
  switch (kind) {
    case 'schema':
      return Database;
    case 'draft':
      return FileCode2;
    case 'goal':
      return Flag;
    case 'skill':
      return Sparkles;
    case 'annotation':
      return MessageSquare;
    case 'blueprint':
    case 'change_blueprint':
    default:
      return Box;
  }
}

function SectionTitle({ label, count }: { label: string; count: number }) {
  return (
    <h4 className="mb-2 flex items-center gap-2 px-1 font-mono text-[10px] uppercase tracking-[0.12em] text-faint">
      {label}
      <span className="rounded bg-raised px-1 text-[9.5px] text-muted">{count}</span>
    </h4>
  );
}

function ArtifactRow({
  row,
  selected,
  onSelect,
}: {
  row: ChangedArtifactRow;
  selected: boolean;
  onSelect: () => void;
}) {
  const Icon = iconForKind(row.kind);
  return (
    <button
      type="button"
      data-source-control-row="artifact"
      data-row-id={row.id}
      data-artifact-id={row.artifactId}
      data-artifact-kind={row.kind}
      aria-pressed={selected}
      onClick={onSelect}
      className={`flex w-full items-start gap-2.5 rounded-lg border px-2.5 py-2 text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
        selected
          ? 'border-accent/40 bg-accent/10'
          : 'border-transparent hover:border-line hover:bg-raised/60'
      }`}
    >
      <Icon className="mt-0.5 h-4 w-4 shrink-0 text-muted" aria-hidden="true" />
      <span className="min-w-0 flex-1">
        <span className="block truncate text-[12.5px] font-medium text-ink">{row.title}</span>
        <span className="mt-0.5 block truncate text-[11px] text-muted">{row.subtitle}</span>
      </span>
      <span
        className={`mt-0.5 rounded border px-1.5 py-0.5 font-mono text-[10px] ${BADGE_CLASS[row.badge]}`}
      >
        {row.badge}
      </span>
    </button>
  );
}

function FileRow({
  row,
  selected,
  onSelect,
}: {
  row: ReturnType<typeof sourceControlModel>['files'][number];
  selected: boolean;
  onSelect: () => void;
}) {
  return (
    <button
      type="button"
      data-source-control-row="file"
      data-row-id={row.path}
      aria-pressed={selected}
      onClick={onSelect}
      className={`flex w-full items-start gap-2.5 rounded-lg border px-2.5 py-2 text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
        selected
          ? 'border-accent/40 bg-accent/10'
          : 'border-transparent hover:border-line hover:bg-raised/60'
      }`}
    >
      <FileCode2 className="mt-0.5 h-4 w-4 shrink-0 text-muted" aria-hidden="true" />
      <span className="min-w-0 flex-1">
        <span className="block truncate font-mono text-[12px] text-ink">{row.path}</span>
        <span className="mt-0.5 block text-[11px] text-muted">
          <span className="text-ok">+{row.addedLines}</span>{' '}
          <span className="text-err">−{row.removedLines}</span>
        </span>
      </span>
      <span
        className={`mt-0.5 rounded border px-1.5 py-0.5 font-mono text-[10px] ${BADGE_CLASS[row.badge]}`}
      >
        {row.badge}
      </span>
    </button>
  );
}

/** Right-side Source Control overlay: changed artifacts, changed files and diffs. */
export default function SourceControlDrawer({
  open,
  scope,
  data,
  loading = false,
  error = null,
  focus = null,
  onClose,
  onReview,
  onReviewFile,
}: SourceControlDrawerProps) {
  const [tab, setTab] = useState<'changes' | 'history'>('changes');
  const [selectedKey, setSelectedKey] = useState<string | null>(null);
  const { width, onResizePointerDown, onResizeKeyDown } = useDrawerResize();
  const model = useMemo(() => sourceControlModel(data), [data]);
  const history = useMemo(() => historyRows(data), [data]);

  useEffect(() => {
    if (!open) return undefined;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open, onClose]);

  useEffect(() => {
    if (!open) return;
    const found = initialSelection(model, focus);
    if (!found) {
      setSelectedKey(null);
      return;
    }
    setSelectedKey(found.kind === 'artifact' ? `artifact:${found.row.id}` : `file:${found.row.id}`);
    // Only reset when opened or the requested focus changes; background reloads
    // must keep the user's current row selected.
  }, [open, focus?.kind, focus?.id]);

  if (!open) return null;

  const selection: SourceControlSelection | null = (() => {
    if (selectedKey?.startsWith('artifact:')) {
      const id = selectedKey.slice('artifact:'.length);
      const row = model.artifacts.find((entry) => entry.id === id);
      if (row) return { kind: 'artifact', row };
    }
    if (selectedKey?.startsWith('file:')) {
      const id = selectedKey.slice('file:'.length);
      const row = model.files.find((entry) => entry.id === id);
      if (row) return { kind: 'file', row };
    }
    return initialSelection(model, focus);
  })();

  const selectedArtifact = selection?.kind === 'artifact' ? selection.row : null;
  const selectedFile = selection?.kind === 'file' ? selection.row : null;
  const headerTitle = selectedArtifact?.title ?? selectedFile?.path ?? 'No changes selected';
  const typeChip = selectedArtifact?.typeChip ?? selectedFile?.typeChip ?? 'change';
  const diffText = selectedArtifact?.diffText ?? selectedFile?.diffText;
  const subtitle =
    selectedArtifact?.subtitle ??
    (selectedFile ? selectedFile.rows.map((row) => row.functionName).join(', ') : '');

  return (
    <div
      data-source-control-overlay
      className="fixed inset-0 z-50 flex justify-end"
      role="presentation"
    >
      <button
        type="button"
        aria-label="Close Source Control backdrop"
        data-source-control-backdrop
        onClick={onClose}
        className="absolute inset-0 cursor-default bg-black/55 backdrop-blur-[1px]"
      />
      <aside
        data-source-control-drawer
        role="dialog"
        aria-modal="true"
        aria-label="Source Control"
        className="relative flex h-full w-full flex-col border-l border-line-strong bg-surface shadow-2xl sm:w-[60vw] sm:min-w-[680px] sm:max-w-[1040px]"
        style={
          width
            ? {
                width,
                maxWidth: '100vw',
                minWidth: Math.min(680, typeof window === 'undefined' ? 680 : window.innerWidth),
              }
            : undefined
        }
      >
        <div
          role="separator"
          aria-orientation="vertical"
          aria-label="Resize Source Control drawer"
          aria-valuenow={width ? Math.round(width) : undefined}
          tabIndex={0}
          data-source-control-resizer
          onPointerDown={onResizePointerDown}
          onKeyDown={onResizeKeyDown}
          title="Drag left to expand Source Control"
          className="absolute inset-y-0 left-0 z-10 w-2 cursor-col-resize touch-none transition-colors hover:bg-accent/30 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
        />
        <header className="flex shrink-0 items-center gap-3 border-b border-line px-4 py-3">
          <div className="min-w-0">
            <h3 className="flex items-center gap-2 text-[15px] font-semibold text-ink">
              Source Control
            </h3>
            <p className="mt-0.5 text-[11px] text-muted">
              {model.total} changed
              {scope ? ` · ${scope.label}` : ''}
            </p>
          </div>
          <span className="ml-auto inline-flex items-center gap-2">
            {loading ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin text-muted" aria-hidden="true" />
            ) : null}
            <button
              type="button"
              data-source-control-close
              aria-label="Close Source Control"
              onClick={onClose}
              className="rounded p-1 text-faint transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
            >
              <X className="h-4 w-4" aria-hidden="true" />
            </button>
          </span>
        </header>

        <div className="flex shrink-0 items-center gap-5 border-b border-line px-4">
          {(['changes', 'history'] as const).map((entry) => (
            <button
              key={entry}
              type="button"
              data-source-control-tab={entry}
              aria-selected={tab === entry}
              onClick={() => setTab(entry)}
              className={`relative py-2 text-[12px] font-medium capitalize transition-colors ${
                tab === entry ? 'text-ink' : 'text-muted hover:text-ink'
              }`}
            >
              {entry}
              {tab === entry ? (
                <span className="absolute inset-x-0 -bottom-px h-0.5 bg-accent" aria-hidden="true" />
              ) : null}
            </button>
          ))}
          {error ? <span className="ml-auto truncate text-[11px] text-err">{error}</span> : null}
        </div>

        {tab === 'history' ? (
          <div data-source-control-history className="min-h-0 flex-1 overflow-y-auto p-4">
            {history.length === 0 ? (
              <p className="rounded-xl border border-dashed border-line p-4 text-center text-[12px] text-muted">
                No source control history yet.
              </p>
            ) : (
              <div className="space-y-2">
                {history.map((row) => (
                  <article
                    key={row.id}
                    className="flex items-start gap-3 rounded-lg border border-line bg-bg px-3 py-2"
                  >
                    <span
                      className={`mt-1 h-2 w-2 shrink-0 rounded-full ${
                        row.tone === 'artifact' ? 'bg-accent' : 'bg-info'
                      }`}
                    />
                    <span className="min-w-0 flex-1">
                      <span className="block truncate text-[12.5px] text-ink">{row.title}</span>
                      <span className="mt-0.5 block truncate text-[11px] text-muted">{row.detail}</span>
                    </span>
                    <span className="shrink-0 font-mono text-[10px] text-faint">
                      {row.createdAt.slice(0, 19).replace('T', ' ')}
                    </span>
                  </article>
                ))}
              </div>
            )}
          </div>
        ) : (
          <div className="grid min-h-0 flex-1 grid-cols-1 md:grid-cols-[minmax(250px,320px)_1fr]">
            <nav className="min-h-0 overflow-y-auto border-b border-line p-3 md:border-b-0 md:border-r">
              <SectionTitle label="CHANGED BLUEPRINTS" count={model.artifacts.length} />
              <div className="space-y-1">
                {model.artifacts.length === 0 ? (
                  <p className="px-2 py-1 text-[11px] text-faint">No blueprint changes.</p>
                ) : (
                  model.artifacts.map((row) => (
                    <ArtifactRow
                      key={row.id}
                      row={row}
                      selected={selectedArtifact?.id === row.id}
                      onSelect={() => setSelectedKey(`artifact:${row.id}`)}
                    />
                  ))
                )}
              </div>

              <div className="mt-4">
                <SectionTitle label="CHANGED FILES" count={model.files.length} />
                <div className="space-y-1">
                  {model.files.length === 0 ? (
                    <p className="px-2 py-1 text-[11px] text-faint">No file changes.</p>
                  ) : (
                    model.files.map((row) => (
                      <FileRow
                        key={row.id}
                        row={row}
                        selected={selectedFile?.id === row.id}
                        onSelect={() => setSelectedKey(`file:${row.id}`)}
                      />
                    ))
                  )}
                </div>
              </div>
            </nav>

            <section className="flex min-h-0 flex-col overflow-hidden p-4">
              {selection ? (
                <>
                  <div className="flex shrink-0 flex-wrap items-center gap-2">
                    <h4 className="min-w-0 truncate text-[13.5px] font-semibold text-ink">
                      {headerTitle}
                    </h4>
                    <span className="rounded border border-accent/35 bg-accent/10 px-1.5 py-0.5 font-mono text-[10px] text-accent">
                      {typeChip}
                    </span>
                    {onReview && selectedArtifact && !selectedArtifact.reviewedAt ? (
                      <button
                        type="button"
                        data-source-control-review
                        onClick={() => onReview(selectedArtifact.id)}
                        className="ml-auto rounded border border-accent/40 bg-accent/10 px-2 py-0.5 text-[11px] font-medium text-accent hover:bg-accent/15"
                      >
                        Mark reviewed
                      </button>
                    ) : null}
                    {onReviewFile && selectedFile && selectedFile.rows.some((row) => !row.reviewedAt) ? (
                      <button
                        type="button"
                        data-source-control-review-file
                        onClick={() =>
                          onReviewFile(
                            Array.from(
                              new Set(
                                selectedFile.rows
                                  .filter((row) => !row.reviewedAt)
                                  .map((row) => row.functionId)
                              )
                            )
                          )
                        }
                        className="ml-auto rounded border border-accent/40 bg-accent/10 px-2 py-0.5 text-[11px] font-medium text-accent hover:bg-accent/15"
                      >
                        Mark reviewed
                      </button>
                    ) : null}
                  </div>
                  {subtitle ? <p className="mt-1 text-[11.5px] text-muted">{subtitle}</p> : null}
                  <DiffViewer
                    diffText={diffText}
                    view="unified"
                    maxHeightClass="max-h-[calc(100vh-250px)]"
                    testId="source-control-diff"
                  />
                </>
              ) : (
                <div className="grid flex-1 place-items-center rounded-xl border border-dashed border-line p-6 text-center text-[12px] text-muted">
                  <span>
                    <FileText className="mx-auto mb-2 h-5 w-5 text-faint" aria-hidden="true" />
                    No changes to show in this project yet.
                  </span>
                </div>
              )}
              <footer className="mt-3 shrink-0 border-t border-line/70 pt-2 text-[10.5px] text-faint">
                Tracked locally by fnscope — includes blueprints and schemas, not only Git files.
              </footer>
            </section>
          </div>
        )}
      </aside>
    </div>
  );
}
