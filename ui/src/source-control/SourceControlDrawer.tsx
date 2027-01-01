import React, { useEffect, useMemo, useRef, useState } from 'react';
import { FileText, Loader2, X } from 'lucide-react';
import type { ScopeDescriptor, SourceControlResponse } from '../types/index';
import DiffViewer from './DiffViewer';
import SourceControlHistory from './SourceControlHistory';
import SourceControlNav from './SourceControlNav';
import { useDrawerResize } from './useDrawerResize';
import {
  filterSourceControl,
  historyRows,
  historySelection,
  initialSelection,
  sourceControlModel,
  type HistoryRow,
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
  const [query, setQuery] = useState('');
  const [blueprintsOpen, setBlueprintsOpen] = useState(true);
  const [filesOpen, setFilesOpen] = useState(true);
  const [pendingReveal, setPendingReveal] = useState<{
    kind: 'artifact' | 'file';
    rowId: string;
  } | null>(null);
  const drawerRef = useRef<HTMLElement | null>(null);
  const { width, onResizePointerDown, onResizeKeyDown } = useDrawerResize();
  const model = useMemo(() => sourceControlModel(data), [data]);
  const history = useMemo(() => historyRows(data), [data]);
  const filtered = useMemo(() => filterSourceControl(model, query), [model, query]);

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
    setQuery('');
    if (found.kind === 'artifact') {
      setBlueprintsOpen(true);
      setSelectedKey(`artifact:${found.row.id}`);
    } else {
      setFilesOpen(true);
      setSelectedKey(`file:${found.row.id}`);
    }
    // Only reset when opened or the requested focus changes; background reloads
    // must keep the user's current row selected.
  }, [open, focus?.kind, focus?.id]);

  useEffect(() => {
    if (!pendingReveal || tab !== 'changes') return;
    const root = drawerRef.current;
    if (!root) return;
    const rows = Array.from(root.querySelectorAll<HTMLElement>('[data-source-control-row]'));
    const node = rows.find(
      (entry) =>
        entry.dataset.sourceControlRow === pendingReveal.kind &&
        entry.dataset.rowId === pendingReveal.rowId
    );
    if (!node) return;
    node.scrollIntoView?.({ block: 'nearest' });
    node.focus?.({ preventScroll: true });
    setPendingReveal(null);
  }, [pendingReveal, tab, blueprintsOpen, filesOpen, filtered.active, model]);

  if (!open) return null;

  const selectedFull: SourceControlSelection | null = (() => {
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

  const selection: SourceControlSelection | null = (() => {
    if (!filtered.active) return selectedFull;
    if (selectedFull?.kind === 'artifact') {
      const row = filtered.artifacts.find((entry) => entry.id === selectedFull.row.id);
      if (row) return { kind: 'artifact', row };
    }
    if (selectedFull?.kind === 'file') {
      const row = filtered.files.find((entry) => entry.id === selectedFull.row.id);
      if (row) return { kind: 'file', row };
    }
    if (filtered.artifacts.length) return { kind: 'artifact', row: filtered.artifacts[0] };
    if (filtered.files.length) return { kind: 'file', row: filtered.files[0] };
    return null;
  })();

  const selectedArtifact = selection?.kind === 'artifact' ? selection.row : null;
  const selectedFile = selection?.kind === 'file' ? selection.row : null;
  const headerTitle = selectedArtifact?.title ?? selectedFile?.path ?? 'No changes selected';
  const typeChip = selectedArtifact?.typeChip ?? selectedFile?.typeChip ?? 'change';
  const diffText = selectedArtifact?.diffText ?? selectedFile?.diffText;
  const subtitle =
    selectedArtifact?.subtitle ??
    (selectedFile ? selectedFile.rows.map((row) => row.functionName).join(', ') : '');

  const openHistoryRow = (row: HistoryRow) => {
    setTab('changes');
    setQuery('');
    const target = historySelection(model, row);
    if (!target) {
      setPendingReveal(null);
      return;
    }
    if (target.kind === 'artifact') {
      setBlueprintsOpen(true);
      setSelectedKey(`artifact:${target.id}`);
      setPendingReveal({ kind: 'artifact', rowId: target.id });
    } else {
      setFilesOpen(true);
      setSelectedKey(`file:${target.id}`);
      setPendingReveal({ kind: 'file', rowId: target.id });
    }
  };

  const minWidth = Math.min(720, typeof window === 'undefined' ? 720 : window.innerWidth);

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
        ref={drawerRef}
        data-source-control-drawer
        role="dialog"
        aria-modal="true"
        aria-label="Source Control"
        className="relative flex h-full w-full flex-col border-l border-line-strong bg-surface shadow-2xl sm:w-[92vw] sm:min-w-[min(720px,92vw)] sm:max-w-[96vw]"
        style={width ? { width, maxWidth: '100vw', minWidth } : undefined}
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
            <SourceControlHistory rows={history} onOpen={openHistoryRow} />
          </div>
        ) : (
          <div className="grid min-h-0 flex-1 grid-cols-1 md:grid-cols-[minmax(260px,320px)_minmax(0,1fr)] md:grid-rows-[minmax(0,1fr)]">
            <nav className="min-h-0 overflow-y-auto border-b border-line p-3 md:border-b-0 md:border-r">
              <SourceControlNav
                filtered={filtered}
                totalArtifacts={model.artifacts.length}
                totalFiles={model.files.length}
                query={query}
                onQueryChange={setQuery}
                blueprintsOpen={blueprintsOpen}
                filesOpen={filesOpen}
                onToggleBlueprints={() => setBlueprintsOpen((current) => !current)}
                onToggleFiles={() => setFilesOpen((current) => !current)}
                selectedArtifactId={selectedArtifact?.id}
                selectedFileId={selectedFile?.id}
                onSelectArtifact={(row) => setSelectedKey(`artifact:${row.id}`)}
                onSelectFile={(row) => setSelectedKey(`file:${row.id}`)}
                blueprintLabel="CHANGED BLUEPRINTS"
                fileLabel="CHANGED FILES"
              />
            </nav>

            <section className="flex min-h-0 min-w-0 flex-col overflow-hidden p-4">
              {selection ? (
                <>
                  <div className="flex shrink-0 flex-wrap items-center gap-2">
                    <h4 className="min-w-0 truncate text-[13.5px] font-semibold text-ink">
                      {headerTitle}
                    </h4>
                    <span className="rounded border border-accent/35 bg-accent/10 px-1.5 py-0.5 font-mono text-[10px] text-accent">
                      {typeChip}
                    </span>
                    {selectedArtifact?.pendingApproval ? (
                      <span
                        data-source-control-approval-header
                        className="rounded border border-warn/40 bg-warn/10 px-1.5 py-0.5 text-[10px] font-medium text-warn"
                      >
                        Awaiting approval
                      </span>
                    ) : null}
                    {onReview && selectedArtifact && !selectedArtifact.reviewedAt && !selectedArtifact.pendingApproval ? (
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
                  {subtitle ? <p className="mt-1 shrink-0 text-[11.5px] text-muted">{subtitle}</p> : null}
                  <DiffViewer
                    diffText={diffText}
                    view="unified"
                    fill
                    testId="source-control-diff"
                  />
                </>
              ) : (
                <div className="grid flex-1 place-items-center rounded-xl border border-dashed border-line p-6 text-center text-[12px] text-muted">
                  <span>
                    <FileText className="mx-auto mb-2 h-5 w-5 text-faint" aria-hidden="true" />
                    {filtered.active
                      ? 'No changes match your search.'
                      : 'No changes to show in this project yet.'}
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
