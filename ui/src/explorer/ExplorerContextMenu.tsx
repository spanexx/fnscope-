import React, { useEffect, useRef } from 'react';
import { shortcutLabel } from '../state/shortcuts';

export interface ExplorerMenuTarget {
  x: number;
  y: number;
  folder: string;
  file?: string | null;
}

interface ExplorerContextMenuProps {
  target: ExplorerMenuTarget;
  onClose: () => void;
  onNewFile: () => void;
  onNewFolder: () => void;
  onRename?: () => void;
  onDelete?: () => void;
  onFind: () => void;
  onCopyPath: () => void;
  onCopyRelativePath: () => void;
  onExpandAll: () => void;
  onCollapseAll: () => void;
}

/** Right-click explorer menu shaped like an IDE file tree. */
export default function ExplorerContextMenu({
  target,
  onClose,
  onNewFile,
  onNewFolder,
  onRename,
  onDelete,
  onFind,
  onCopyPath,
  onCopyRelativePath,
  onExpandAll,
  onCollapseAll,
}: ExplorerContextMenuProps) {
  const menuRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const onPointer = (event: PointerEvent) => {
      if (menuRef.current?.contains(event.target as Node)) return;
      onClose();
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.stopPropagation();
        onClose();
      }
    };
    document.addEventListener('pointerdown', onPointer, true);
    document.addEventListener('keydown', onKey, true);
    return () => {
      document.removeEventListener('pointerdown', onPointer, true);
      document.removeEventListener('keydown', onKey, true);
    };
  }, [onClose]);

  const run = (action: () => void) => () => {
    onClose();
    action();
  };
  const itemClass =
    'flex w-full items-center justify-between gap-4 rounded px-2 py-1 text-left text-[12px] text-ink hover:bg-wash focus-visible:bg-wash focus-visible:outline-none disabled:opacity-45';
  const keyClass = 'font-mono text-[10.5px] text-faint';
  const item = (label: string, action: (() => void) | undefined, hint?: string) =>
    action ? (
      <button type="button" role="menuitem" className={itemClass} onClick={run(action)}>
        <span className="truncate">{label}</span>
        {hint ? <span className={keyClass}>{shortcutLabel(hint)}</span> : null}
      </button>
    ) : null;
  const sep = (id: string) => <div key={id} role="separator" className="my-1 h-px bg-line/70" />;

  const left = Math.min(target.x, Math.max(8, window.innerWidth - 232));
  const top = Math.min(target.y, Math.max(8, window.innerHeight - 300));
  return (
    <div
      ref={menuRef}
      role="menu"
      aria-label="Explorer actions"
      data-explorer-context-menu
      className="fixed z-[140] w-56 rounded-lg border border-line bg-surface p-1 shadow-xl"
      style={{ left, top }}
      onContextMenu={(event) => {
        event.preventDefault();
        event.stopPropagation();
      }}
    >
      {item('New File', onNewFile, 'Mod+N')}
      {item('New Folder', onNewFolder, 'Alt+N')}
      {target.file ? sep('file-sep') : null}
      {target.file ? item('Rename', onRename, 'F2') : null}
      {target.file ? item('Delete', onDelete, 'Delete') : null}
      {sep('find-sep')}
      {item('Find in Folder…', onFind, 'Mod+Shift+F')}
      {item('Copy Path', onCopyPath)}
      {item('Copy Relative Path', onCopyRelativePath)}
      {sep('tree-sep')}
      {item('Expand All', onExpandAll)}
      {item('Collapse All', onCollapseAll)}
    </div>
  );
}
