import React from 'react';
import FileEditor, { type FileChangeSignal } from '../components/FileEditor';
import { normalizePath } from '../explorer';
import type { EditorReveal } from './editorReveal';
import type { FnGraph, ScopeDescriptor, ScopeFileEntry } from '../types/index';
import FileWorkspacePanel from './FileWorkspacePanel';

interface FileEditorSurfaceProps {
  scope: ScopeDescriptor;
  openFile: string;
  graph: FnGraph | null;
  files: ScopeFileEntry[];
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
  onDirtyChange: (dirty: boolean) => void;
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
  onDirtyChange,
}: FileEditorSurfaceProps) {
  const hasFunctions = Boolean(
    graph?.functions.some((fn) => normalizePath(fn.filePath) === normalizePath(openFile))
  );
  const editor = (
    <FileEditor
      key={`${scope.id}:${openFile}`}
      scopeId={scope.id}
      path={openFile}
      hasFunctions={hasFunctions}
      reveal={reveal}
      changeSignal={changeSignal}
      detached={detached}
      onToggleDetach={canDetach ? onToggleDetach : undefined}
      onClose={onClose}
      onFocusNode={() => onFocusNode('file', openFile)}
      onDirtyChange={onDirtyChange}
    />
  );
  if (!detached) return editor;
  return (
    <FileWorkspacePanel
      scope={scope}
      graph={graph}
      files={files}
      filesTruncated={filesTruncated}
      selectedId={selectedId}
      openFile={openFile}
      onSelect={onSelect}
      onOpenFunction={onOpenFunction}
      onOpenFile={onOpenFile}
    >
      {editor}
    </FileWorkspacePanel>
  );
}
