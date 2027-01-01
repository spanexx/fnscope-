import React, { useMemo, useState } from 'react';
import FileEditor, { type FileChangeSignal } from '../components/FileEditor';
import GoalInspector from '../goals/GoalInspector';
import { isGoalFilePath } from '../goals/goalReview';
import { normalizePath } from '../explorer';
import { functionLineRange, type EditorReveal } from './editorReveal';
import type {
  SourceControlHostController,
  SourceControlLineRange,
} from '../source-control';
import { sourceControlForFile } from '../source-control';
import type { FnGraph, ScopeDescriptor, ScopeFileEntry } from '../types/index';
import FileWorkspacePanel from './FileWorkspacePanel';

interface FileEditorSurfaceProps {
  scope: ScopeDescriptor;
  openFile: string;
  graph: FnGraph | null;
  files: ScopeFileEntry[];
  directories?: string[];
  filesTruncated: boolean;
  selectedId: string | null;
  reveal?: EditorReveal | null;
  changeSignal: FileChangeSignal;
  detached: boolean;
  canDetach: boolean;
  onToggleDetach: () => void;
  onClose: () => void;
  onFocusNode: (level: 'function' | 'class' | 'file' | 'module' | 'project', id: string) => void;
  onSelect: (id: string) => void;
  onOpenFunction: (id: string) => void;
  onOpenFile: (path: string) => void;
  onCreateFile?: (path: string, content: string) => Promise<boolean>;
  onCreateFolder?: (path: string) => Promise<boolean>;
  onRenameFile?: (path: string, newPath: string) => Promise<boolean>;
  onDeleteFile?: (path: string) => Promise<boolean>;
  onDirtyChange: (dirty: boolean) => void;
  sourceControl: SourceControlHostController;
}

/**
 * Chooses the docked editor or the detached explorer+editor surface without
 * adding a canvas view or forcing file state into CanvasSelection.
 */
export default function FileEditorSurface({
  scope,
  openFile,
  graph,
  files,
  directories = [],
  filesTruncated,
  selectedId,
  reveal = null,
  changeSignal,
  detached,
  canDetach,
  onToggleDetach,
  onClose,
  onFocusNode,
  onSelect,
  onOpenFunction,
  onOpenFile,
  onCreateFile,
  onCreateFolder,
  onRenameFile,
  onDeleteFile,
  onDirtyChange,
  sourceControl,
}: FileEditorSurfaceProps) {
  const [goalReload, setGoalReload] = useState(0);
  const [editorDirty, setEditorDirty] = useState(false);
  const goalFile = isGoalFilePath(openFile);
  const hasFunctions = Boolean(
    graph?.functions.some((fn) => normalizePath(fn.filePath) === normalizePath(openFile))
  );
  const fileSummary = useMemo(
    () => sourceControlForFile(sourceControl.data, openFile),
    [sourceControl.data, openFile]
  );
  const sourceControlRanges = useMemo<SourceControlLineRange[]>(() => {
    if (!graph) return [];
    const target = normalizePath(openFile);
    const pending = new Set(fileSummary.pendingFunctionIds);
    const reviewed = new Set(fileSummary.reviewedFunctionIds);
    const ranges: SourceControlLineRange[] = [];
    for (const fn of graph.functions) {
      if (normalizePath(fn.filePath) !== target) continue;
      const range = functionLineRange(fn);
      if (pending.has(fn.id)) ranges.push({ ...range, status: 'pending' });
      else if (reviewed.has(fn.id)) ranges.push({ ...range, status: 'accepted' });
    }
    return ranges;
  }, [graph, openFile, fileSummary]);
  const sourceControlFile = {
    pendingCount: fileSummary.pendingCount,
    reviewedCount: fileSummary.reviewedCount,
    totalCount: fileSummary.totalCount,
    onOpen: () => sourceControl.openFile(openFile),
    ...(fileSummary.pendingFunctionIds.length
      ? { onReview: () => sourceControl.reviewFile(fileSummary.pendingFunctionIds) }
      : {}),
  };
  const handleDirtyChange = (dirty: boolean) => {
    setEditorDirty(dirty);
    onDirtyChange(dirty);
  };
  const editor = (
    <FileEditor
      key={`${scope.id}:${openFile}${goalFile ? `:${goalReload}` : ''}`}
      scopeId={scope.id}
      path={openFile}
      hasFunctions={hasFunctions}
      reveal={reveal}
      changeSignal={changeSignal}
      sourceControl={sourceControlFile}
      sourceControlRanges={sourceControlRanges}
      detached={detached}
      onToggleDetach={canDetach ? onToggleDetach : undefined}
      onClose={onClose}
      onFocusNode={() => onFocusNode('file', openFile)}
      onDirtyChange={handleDirtyChange}
      onRenameSuggested={
        onRenameFile ? (nextPath) => onRenameFile(openFile, nextPath) : undefined
      }
    />
  );
  const surface = goalFile ? (
    <div className="flex h-full min-h-0 flex-col">
      <GoalInspector
        scope={scope}
        dirty={editorDirty}
        onChanged={() => setGoalReload((value) => value + 1)}
      />
      <div className="min-h-0 flex-1 overflow-hidden">{editor}</div>
    </div>
  ) : (
    editor
  );
  if (!detached) return surface;
  return (
    <FileWorkspacePanel
      scope={scope}
      graph={graph}
      files={files}
      directories={directories}
      filesTruncated={filesTruncated}
      selectedId={selectedId}
      openFile={openFile}
      onSelect={onSelect}
      onOpenFunction={onOpenFunction}
      onOpenFile={onOpenFile}
      onCreateFile={onCreateFile}
      onCreateFolder={onCreateFolder}
      onRenameFile={onRenameFile}
      onDeleteFile={onDeleteFile}
    >
      {surface}
    </FileWorkspacePanel>
  );
}
