import React, { useCallback, useEffect, useRef, useState } from 'react';
import { EditorState } from '@codemirror/state';
import { EditorView } from '@codemirror/view';
import {
  AlertTriangle,
  Check,
  ExternalLink,
  FileCode,
  Loader2,
  Network,
  PanelBottom,
  X,
} from 'lucide-react';
import Badge from './Badge';
import Button from './Button';
import IconButton from './IconButton';
import { ErrorState, LoadingState } from './StatusState';
import { fileEditorExtensions } from './fileEditorSupport';
import {
  conflictFromError,
  errorText,
  normalizeFilePath,
  type FileConflict,
} from './fileEditorModel';
import { ApiError, fetchFileContent, saveFileContent } from '../api';
import { languageForPath } from '../graph/graph';
import type { FileContentResponse, FileSaveResponse } from '../types/index';

/** External-change signal delivered by App for GraphChanged / WorkspaceInvalidated. */
export interface FileChangeSignal {
  seq: number;
  paths: string[];
}

interface FileEditorProps {
  scopeId: string;
  path: string;
  /** True when the manifest has at least one parsed function in this file. */
  hasFunctions: boolean;
  changeSignal: FileChangeSignal;
  /** True while the editor lives in a floating or native detached surface. */
  detached?: boolean;
  onToggleDetach?: () => void;
  onClose: () => void;
  onFocusNode: () => void;
  onSaved?: (result: FileSaveResponse) => void;
  onDirtyChange?: (dirty: boolean) => void;
}

/**
 * Editable full-file surface rendered in the drawer, orthogonal to the locked
 * five canvas views. CodeMirror owns the buffer; React owns load, debounced
 * autosave, conflict and delivery state.
 */
export default function FileEditor({
  scopeId,
  path,
  hasFunctions,
  changeSignal,
  detached = false,
  onToggleDetach,
  onClose,
  onFocusNode,
  onSaved,
  onDirtyChange,
}: FileEditorProps) {
  const [snapshot, setSnapshot] = useState<FileContentResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [dirty, setDirty] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [conflict, setConflict] = useState<FileConflict | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [editTick, setEditTick] = useState(0);
  const hostRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const snapshotRef = useRef<FileContentResponse | null>(null);
  const savedRef = useRef('');
  const dirtyRef = useRef(false);
  const applyingRef = useRef(false);
  const savingRef = useRef(false);
  const checkingRef = useRef(false);
  const mountedRef = useRef(true);
  const saveRef = useRef<() => void>(() => {});
  const onDirtyChangeRef = useRef(onDirtyChange);
  onDirtyChangeRef.current = onDirtyChange;
  const onSavedRef = useRef(onSaved);
  onSavedRef.current = onSaved;
  const lastSignalSeq = useRef(changeSignal.seq);

  useEffect(
    () => () => {
      mountedRef.current = false;
    },
    []
  );

  const updateDirty = useCallback((next: boolean) => {
    if (dirtyRef.current === next) return;
    dirtyRef.current = next;
    setDirty(next);
    if (next) setNotice(null);
  }, []);

  const applySnapshot = useCallback((next: FileContentResponse) => {
    snapshotRef.current = next;
    savedRef.current = next.content;
    setSnapshot(next);
    updateDirty(false);
    setConflict(null);
    setNotice(null);
    setError(null);
    const view = viewRef.current;
    if (view && view.state.doc.toString() !== next.content) {
      applyingRef.current = true;
      view.dispatch({
        changes: { from: 0, to: view.state.doc.length, insert: next.content },
      });
      applyingRef.current = false;
    }
  }, [updateDirty]);

  const loadFromDisk = useCallback(
    async (signal?: AbortSignal) => {
      setLoading(true);
      setLoadError(null);
      try {
        const next = await fetchFileContent(scopeId, path, signal);
        snapshotRef.current = next;
        savedRef.current = next.content;
        setSnapshot(next);
        setLoading(false);
        updateDirty(false);
      } catch (caught) {
        if (signal?.aborted) return;
        setLoadError(errorText(caught));
        setLoading(false);
      }
    },
    [scopeId, path, updateDirty]
  );

  useEffect(() => {
    const controller = new AbortController();
    void loadFromDisk(controller.signal);
    return () => controller.abort();
  }, [loadFromDisk]);

  const ready = snapshot !== null;
  useEffect(() => {
    if (!ready || !hostRef.current || viewRef.current) return undefined;
    const initial = snapshotRef.current;
    if (!initial) return undefined;
    const view = new EditorView({
      state: EditorState.create({
        doc: initial.content,
        extensions: [
          fileEditorExtensions(path, () => saveRef.current()),
          EditorView.updateListener.of((update) => {
            if (!update.docChanged || applyingRef.current) return;
            const doc = update.state.doc;
            // Length check first avoids copying the whole file on every keystroke.
            const nextDirty =
              doc.length !== savedRef.current.length
                ? true
                : doc.toString() !== savedRef.current;
            updateDirty(nextDirty);
            setEditTick((tick) => tick + 1);
          }),
        ],
      }),
      parent: hostRef.current,
    });
    viewRef.current = view;
    return () => {
      view.destroy();
      viewRef.current = null;
    };
  }, [ready, path, updateDirty]);

  useEffect(() => {
    onDirtyChangeRef.current?.(dirty);
  }, [dirty]);

  useEffect(
    () => () => {
      onDirtyChangeRef.current?.(false);
    },
    []
  );

  const checkExternal = useCallback(async () => {
    if (!snapshotRef.current || savingRef.current || checkingRef.current) return;
    checkingRef.current = true;
    try {
      const next = await fetchFileContent(scopeId, path);
      if (!mountedRef.current) return;
      const base = snapshotRef.current;
      if (!base) return;
      if (next.hash === base.hash) {
        setConflict(null);
        setError((current) =>
          current === 'File no longer exists on disk' ? null : current
        );
        return;
      }
      if (!dirtyRef.current) {
        applySnapshot(next);
      } else {
        setConflict((current) =>
          current && current.currentHash === next.hash
            ? current
            : { currentHash: next.hash, currentMtimeMs: next.mtimeMs }
        );
      }
    } catch (caught) {
      if (mountedRef.current && caught instanceof ApiError && caught.status === 404) {
        setError('File no longer exists on disk');
      }
    } finally {
      checkingRef.current = false;
    }
  }, [scopeId, path, applySnapshot]);

  const performSave = useCallback(
    async (baseHash: string) => {
      const current = snapshotRef.current;
      if (!current || saving || savingRef.current) return;
      const text = viewRef.current ? viewRef.current.state.doc.toString() : current.content;
      savingRef.current = true;
      setSaving(true);
      setError(null);
      setNotice(null);
      try {
        const result = await saveFileContent(scopeId, path, text, baseHash);
        const next: FileContentResponse = {
          ok: true,
          path: result.path,
          content: text,
          size: result.size,
          mtimeMs: result.mtimeMs,
          hash: result.hash,
          readOnly: false,
        };
        snapshotRef.current = next;
        savedRef.current = text;
        setSnapshot(next);
        const docNow = viewRef.current ? viewRef.current.state.doc.toString() : text;
        const stillDirty = docNow !== text;
        updateDirty(stillDirty);
        setConflict(null);
        if (!stillDirty) setNotice('Saved');
        onSavedRef.current?.(result);
      } catch (caught) {
        const stale = conflictFromError(caught);
        if (stale) setConflict(stale);
        else setError(errorText(caught));
      } finally {
        savingRef.current = false;
        setSaving(false);
      }
    },
    [scopeId, path, saving, updateDirty]
  );

  saveRef.current = () => {
    if (!dirtyRef.current || conflict) return;
    void performSave(snapshotRef.current?.hash ?? '');
  };

  // Debounced autosave: every edit resets the 800 ms quiet window. Conflict
  // states pause saving until the user explicitly reloads or overwrites.
  useEffect(() => {
    if (!dirty || saving || conflict) return undefined;
    const timer = window.setTimeout(() => saveRef.current(), 800);
    return () => window.clearTimeout(timer);
  }, [dirty, saving, conflict, editTick, scopeId, path]);

  const reloadLatest = useCallback(async () => {
    setError(null);
    try {
      const next = await fetchFileContent(scopeId, path);
      applySnapshot(next);
      setNotice('Reloaded from disk');
    } catch (caught) {
      setError(errorText(caught));
    }
  }, [scopeId, path, applySnapshot]);

  useEffect(() => {
    if (changeSignal.seq === lastSignalSeq.current) return;
    if (savingRef.current) return;
    lastSignalSeq.current = changeSignal.seq;
    if (!snapshotRef.current) return;
    const target = normalizeFilePath(path);
    const changed = changeSignal.paths.some((entry) => normalizeFilePath(entry) === target);
    if (changeSignal.paths.length > 0 && !changed) return;
    void checkExternal();
  }, [changeSignal.seq, changeSignal.paths, scopeId, path, checkExternal, saving]);

  useEffect(() => {
    const timer = window.setInterval(() => {
      if (document.visibilityState !== 'hidden') void checkExternal();
    }, 3000);
    const onVisibility = () => {
      if (document.visibilityState !== 'hidden') void checkExternal();
    };
    document.addEventListener('visibilitychange', onVisibility);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener('visibilitychange', onVisibility);
    };
  }, [checkExternal]);

  const onKeyDown = (event: React.KeyboardEvent<HTMLDivElement>) => {
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 's') {
      event.preventDefault();
      event.stopPropagation();
      saveRef.current();
    }
  };

  const language = languageForPath(path);
  const overwrite = () => {
    const base = conflict?.currentHash || snapshotRef.current?.hash || '';
    void performSave(base);
  };

  return (
    <div
      className="flex h-full min-h-0 flex-col"
      onKeyDown={onKeyDown}
      data-file-editor={path}
    >
      <div className="flex shrink-0 items-center gap-1.5 border-b border-line px-3 py-2">
        <FileCode className="h-3.5 w-3.5 shrink-0 text-info" aria-hidden="true" />
        <span
          className="min-w-0 flex-1 truncate font-mono text-[12px] text-ink"
          title={path}
        >
          {path}
        </span>
        <Badge tone="neutral">{language}</Badge>
        {saving ? (
          <span className="inline-flex items-center gap-1 whitespace-nowrap text-[11.5px] text-muted">
            <Loader2 className="h-3 w-3 animate-spin" aria-hidden="true" />
            Saving…
          </span>
        ) : dirty ? (
          <span className="inline-flex items-center gap-1.5 whitespace-nowrap text-[11.5px] text-muted">
            <span className="h-1.5 w-1.5 rounded-full bg-accent" aria-hidden="true" />
            Unsaved changes
          </span>
        ) : notice ? (
          <span className="inline-flex items-center gap-1 whitespace-nowrap text-[11px] text-faint">
            <Check className="h-3 w-3 text-ok" aria-hidden="true" />
            {notice}
          </span>
        ) : null}
        <IconButton
          label="Focus on Node canvas"
          size="sm"
          disabled={!hasFunctions}
          title={
            hasFunctions
              ? 'Focus on Node canvas'
              : 'This file has no parsed functions'
          }
          onClick={onFocusNode}
        >
          <Network className="h-3.5 w-3.5" aria-hidden="true" />
        </IconButton>
        {onToggleDetach ? (
          <IconButton
            label={detached ? 'Dock file editor' : 'Detach file editor'}
            size="sm"
            title={detached ? 'Dock file editor' : 'Detach file editor'}
            onClick={onToggleDetach}
          >
            {detached ? (
              <PanelBottom className="h-3.5 w-3.5" aria-hidden="true" />
            ) : (
              <ExternalLink className="h-3.5 w-3.5" aria-hidden="true" />
            )}
          </IconButton>
        ) : null}
        <IconButton label="Close file editor" size="sm" onClick={onClose}>
          <X className="h-3.5 w-3.5" aria-hidden="true" />
        </IconButton>
      </div>

      {conflict ? (
        <div
          role="alert"
          data-file-conflict
          className="flex shrink-0 flex-wrap items-center gap-2 border-b border-warn/40 bg-warn/10 px-3 py-2 text-[12px] leading-5 text-ink"
        >
          <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-warn" aria-hidden="true" />
          <span className="min-w-0 flex-1">
            <strong className="font-semibold">File changed on disk.</strong> Reload to discard
            local edits, or overwrite with the editor buffer.
          </span>
          <Button size="sm" variant="secondary" onClick={() => void reloadLatest()}>
            Reload
          </Button>
          <Button size="sm" variant="primary" onClick={overwrite} disabled={saving}>
            Overwrite
          </Button>
        </div>
      ) : null}

      {error ? (
        <div
          role="alert"
          className="shrink-0 border-b border-err/35 bg-err/10 px-3 py-2 text-[12px] leading-5 text-err"
        >
          {error}
        </div>
      ) : null}

      <div className="min-h-0 flex-1 overflow-hidden">
        {loading ? (
          <LoadingState label={`Loading ${path}`} detail="Reading the file from disk." />
        ) : loadError ? (
          <ErrorState
            compact
            title="File could not be opened"
            message={loadError}
            onRetry={() => void loadFromDisk()}
          />
        ) : (
          <div ref={hostRef} className="fnscope-file-editor h-full min-h-0" />
        )}
      </div>
    </div>
  );
}
