/** State owner for the workspace file inventory and dedicated file editor panel. */
import { useCallback, useEffect, useRef, useState } from 'react';
import { fetchScopeFiles } from './fileApi';
import type { EditorReveal } from './editorReveal';
import type { ScopeFileEntry } from '../types/index';

/** External-change signal delivered to the open file editor. */
export interface FileChangeSignal {
  seq: number;
  paths: string[];
}

interface UseFileWorkspaceOptions {
  scopeId: string | null;
  /** Called after a file opens so App can reveal the drawer and close siblings. */
  onOpenFile?: () => void;
}

/** Owns the file list, open path, dirty guard and external-change ticks. */
export function useFileWorkspace({ scopeId, onOpenFile }: UseFileWorkspaceOptions) {
  const [files, setFiles] = useState<ScopeFileEntry[]>([]);
  const [filesTruncated, setFilesTruncated] = useState(false);
  const [openFile, setOpenFile] = useState<string | null>(null);
  const [editorReveal, setEditorReveal] = useState<EditorReveal | null>(null);
  const [changeSignal, setChangeSignal] = useState<FileChangeSignal>({ seq: 0, paths: [] });
  const dirtyRef = useRef(false);
  const openFileRef = useRef<string | null>(null);
  const revealRef = useRef<EditorReveal | null>(null);
  const onOpenFileRef = useRef(onOpenFile);
  onOpenFileRef.current = onOpenFile;
  const scopeIdRef = useRef(scopeId);
  scopeIdRef.current = scopeId;
  const requestRef = useRef(0);
  const refreshTimer = useRef<number | null>(null);

  const refreshFiles = useCallback(() => {
    const target = scopeIdRef.current;
    if (!target) {
      setFiles([]);
      return;
    }
    const request = ++requestRef.current;
    void fetchScopeFiles(target)
      .then((result) => {
        if (scopeIdRef.current !== target || request !== requestRef.current) return;
        setFiles(result.files);
        setFilesTruncated(result.truncated);
      })
      .catch(() => {
        if (request !== requestRef.current) return;
        setFiles([]);
        setFilesTruncated(false);
      });
  }, []);

  const scheduleRefreshFiles = useCallback(() => {
    if (refreshTimer.current !== null) window.clearTimeout(refreshTimer.current);
    refreshTimer.current = window.setTimeout(() => {
      refreshTimer.current = null;
      refreshFiles();
    }, 250);
  }, [refreshFiles]);

  useEffect(
    () => () => {
      if (refreshTimer.current !== null) window.clearTimeout(refreshTimer.current);
    },
    []
  );

  useEffect(() => {
    requestRef.current += 1;
    if (refreshTimer.current !== null) {
      window.clearTimeout(refreshTimer.current);
      refreshTimer.current = null;
    }
    openFileRef.current = null;
    revealRef.current = null;
    dirtyRef.current = false;
    setOpenFile(null);
    setEditorReveal(null);
    setFiles([]);
    setFilesTruncated(false);
    refreshFiles();
  }, [scopeId, refreshFiles]);

  useEffect(() => {
    const onFocus = () => {
      if (document.visibilityState !== 'hidden') refreshFiles();
    };
    window.addEventListener('focus', onFocus);
    document.addEventListener('visibilitychange', onFocus);
    return () => {
      window.removeEventListener('focus', onFocus);
      document.removeEventListener('visibilitychange', onFocus);
    };
  }, [refreshFiles]);

  const confirmDiscard = useCallback(() => {
    const path = openFileRef.current;
    if (!path || !dirtyRef.current) return true;
    return window.confirm(`Discard unsaved changes to ${path}?`);
  }, []);

  const closeFile = useCallback(() => {
    if (!confirmDiscard()) return false;
    openFileRef.current = null;
    revealRef.current = null;
    dirtyRef.current = false;
    setOpenFile(null);
    setEditorReveal(null);
    return true;
  }, [confirmDiscard]);

  const openFileAt = useCallback(
    (path: string, reveal?: EditorReveal | null) => {
      const target = String(path || '').trim();
      if (!target) return false;
      if (openFileRef.current === target) {
        if (reveal !== undefined) {
          revealRef.current = reveal;
          setEditorReveal(reveal);
        }
        onOpenFileRef.current?.();
        return true;
      }
      if (!confirmDiscard()) return false;
      openFileRef.current = target;
      revealRef.current = reveal ?? null;
      dirtyRef.current = false;
      setOpenFile(target);
      setEditorReveal(reveal ?? null);
      onOpenFileRef.current?.();
      return true;
    },
    [confirmDiscard]
  );

  /** Applies a file target received from another window without a discard prompt. */
  const syncFileTarget = useCallback((path: string | null, reveal: EditorReveal | null) => {
    const target = path ? String(path).trim() : null;
    if (openFileRef.current !== target) {
      openFileRef.current = target;
      dirtyRef.current = false;
      setOpenFile(target);
    }
    const current = revealRef.current;
    const sameReveal =
      current?.fnId === reveal?.fnId &&
      current?.startLine === reveal?.startLine &&
      current?.endLine === reveal?.endLine;
    if (!sameReveal) {
      revealRef.current = reveal;
      setEditorReveal(reveal);
    }
  }, []);

  const setFileDirty = useCallback((dirty: boolean) => {
    dirtyRef.current = dirty;
  }, []);

  const notifyWorkspacePaths = useCallback(
    (paths: string[]) => {
      setChangeSignal((previous) => ({ seq: previous.seq + 1, paths: [...paths] }));
      scheduleRefreshFiles();
    },
    [scheduleRefreshFiles]
  );

  return {
    files,
    filesTruncated,
    openFile,
    editorReveal,
    changeSignal,
    refreshFiles,
    openFileAt,
    syncFileTarget,
    closeFile,
    confirmDiscard,
    setFileDirty,
    notifyWorkspacePaths,
  };
}
