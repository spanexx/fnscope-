/** State owner for the workspace file inventory and dedicated file editor panel. */
import { useCallback, useEffect, useRef, useState } from 'react';
import {
  createScopeFile,
  createScopeFolder,
  deleteScopeFile,
  fetchScopeFiles,
  renameScopeFile,
} from './fileApi';
import { renamedOpenFile, shouldCloseOpenFile } from './fileManagement';
import { holdFilePaths } from './fileMutationGuard';
import type { EditorReveal } from './editorReveal';
import { broadcastWorkspaceMessage } from '../state/panelSync';
import { errorMessage } from '../state/errors';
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
  /** User-facing toast sink for create/rename/delete success and errors. */
  onNotify?: (message: string, tone?: 'info' | 'success' | 'error') => void;
}

/** Owns the file list, open path, dirty guard and external-change ticks. */
export function useFileWorkspace({ scopeId, onOpenFile, onNotify }: UseFileWorkspaceOptions) {
  const [files, setFiles] = useState<ScopeFileEntry[]>([]);
  const [directories, setDirectories] = useState<string[]>([]);
  const [filesTruncated, setFilesTruncated] = useState(false);
  const [openFile, setOpenFile] = useState<string | null>(null);
  const [editorReveal, setEditorReveal] = useState<EditorReveal | null>(null);
  const [changeSignal, setChangeSignal] = useState<FileChangeSignal>({ seq: 0, paths: [] });
  const dirtyRef = useRef(false);
  const openFileRef = useRef<string | null>(null);
  const revealRef = useRef<EditorReveal | null>(null);
  const onOpenFileRef = useRef(onOpenFile);
  onOpenFileRef.current = onOpenFile;
  const onNotifyRef = useRef(onNotify);
  onNotifyRef.current = onNotify;
  const scopeIdRef = useRef(scopeId);
  scopeIdRef.current = scopeId;
  const requestRef = useRef(0);
  const refreshTimer = useRef<number | null>(null);

  const refreshFiles = useCallback(() => {
    const target = scopeIdRef.current;
    if (!target) {
      setFiles([]);
      setDirectories([]);
      return;
    }
    const request = ++requestRef.current;
    void fetchScopeFiles(target)
      .then((result) => {
        if (scopeIdRef.current !== target || request !== requestRef.current) return;
        setFiles(result.files);
        setDirectories(result.directories);
        setFilesTruncated(result.truncated);
      })
      .catch(() => {
        if (request !== requestRef.current) return;
        setFiles([]);
        setDirectories([]);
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
    setDirectories([]);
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

  /** Refresh the inventory and trigger App's immediate graph/workspace refresh. */
  const notifyFileChange = useCallback(
    (paths: string[]) => {
      refreshFiles();
      window.dispatchEvent(
        new CustomEvent('fnscope:workspace-changed', { detail: { paths } })
      );
    },
    [refreshFiles]
  );

  const applyOpenFileRename = useCallback((fromPath: string, toPath: string) => {
    const current = openFileRef.current;
    const next = renamedOpenFile(current, fromPath, toPath);
    if (next === current) return;
    openFileRef.current = next;
    dirtyRef.current = false;
    setOpenFile(next);
  }, []);

  const applyOpenFileRemoval = useCallback((path: string) => {
    if (!shouldCloseOpenFile(openFileRef.current, path)) return;
    openFileRef.current = null;
    revealRef.current = null;
    dirtyRef.current = false;
    setOpenFile(null);
    setEditorReveal(null);
  }, []);

  const createFile = useCallback(
    async (path: string, content = '') => {
      const target = scopeIdRef.current;
      if (!target) return false;
      try {
        const created = await createScopeFile(target, path, content);
        notifyFileChange([created.path]);
        onNotifyRef.current?.(`Created ${created.path}`, 'success');
        openFileAt(created.path);
        return true;
      } catch (caught) {
        onNotifyRef.current?.(errorMessage(caught), 'error');
        return false;
      }
    },
    [notifyFileChange, openFileAt]
  );

  const createFolder = useCallback(
    async (path: string) => {
      const target = scopeIdRef.current;
      if (!target) return false;
      try {
        const created = await createScopeFolder(target, path);
        refreshFiles();
        onNotifyRef.current?.(`Created folder ${created.path}`, 'success');
        return true;
      } catch (caught) {
        onNotifyRef.current?.(errorMessage(caught), 'error');
        return false;
      }
    },
    [refreshFiles]
  );

  const renameFile = useCallback(
    async (path: string, newPath: string) => {
      const target = scopeIdRef.current;
      if (!target) return false;
      if (openFileRef.current === path && dirtyRef.current) {
        const proceed = window.confirm(
          `Rename ${path}? Unsaved changes in the open editor will be discarded.`
        );
        if (!proceed) return false;
      }
      const release = holdFilePaths([path, newPath]);
      try {
        const result = await renameScopeFile(target, path, newPath);
        applyOpenFileRename(path, result.path);
        broadcastWorkspaceMessage({ type: 'file-renamed', from: path, to: result.path });
        notifyFileChange([path, result.path]);
        onNotifyRef.current?.(`Renamed ${path} to ${result.path}`, 'success');
        return true;
      } catch (caught) {
        onNotifyRef.current?.(errorMessage(caught), 'error');
        return false;
      } finally {
        release();
      }
    },
    [applyOpenFileRename, notifyFileChange]
  );

  const deleteFile = useCallback(
    async (path: string) => {
      const target = scopeIdRef.current;
      if (!target) return false;
      const release = holdFilePaths([path]);
      try {
        await deleteScopeFile(target, path);
        applyOpenFileRemoval(path);
        broadcastWorkspaceMessage({ type: 'file-removed', path });
        notifyFileChange([path]);
        onNotifyRef.current?.(`Deleted ${path}`, 'success');
        return true;
      } catch (caught) {
        onNotifyRef.current?.(errorMessage(caught), 'error');
        return false;
      } finally {
        release();
      }
    },
    [applyOpenFileRemoval, notifyFileChange]
  );

  // Other windows broadcast explicit rename/removal so a detached editor follows
  // or closes even though plain snapshots ignore a null open-file target.
  useEffect(() => {
    const onRenamed = (event: Event) => {
      const detail = (event as CustomEvent<{ from?: unknown; to?: unknown }>).detail;
      if (typeof detail?.from !== 'string' || typeof detail?.to !== 'string') return;
      applyOpenFileRename(detail.from, detail.to);
      refreshFiles();
    };
    const onRemoved = (event: Event) => {
      const detail = (event as CustomEvent<{ path?: unknown }>).detail;
      if (typeof detail?.path !== 'string') return;
      applyOpenFileRemoval(detail.path);
      refreshFiles();
    };
    window.addEventListener('fnscope:file-renamed', onRenamed);
    window.addEventListener('fnscope:file-removed', onRemoved);
    return () => {
      window.removeEventListener('fnscope:file-renamed', onRenamed);
      window.removeEventListener('fnscope:file-removed', onRemoved);
    };
  }, [applyOpenFileRemoval, applyOpenFileRename, refreshFiles]);

  return {
    files,
    directories,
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
    createFile,
    createFolder,
    renameFile,
    deleteFile,
  };
}
