import React from 'react';
import { Search as SearchIcon } from 'lucide-react';
import { shortcutLabel } from '../state/shortcuts';

interface ExplorerSearchButtonProps {
  disabled: boolean;
  onOpen: () => void;
}

/** Repository keyword search trigger with its shortcut hint. */
export default function ExplorerSearchButton({ disabled, onOpen }: ExplorerSearchButtonProps) {
  return (
    <button
      type="button"
      data-open-repo-search
      disabled={disabled}
      onClick={onOpen}
      title={`Search the repository (${shortcutLabel('Mod+Shift+F')})`}
      className="mt-2 flex h-8 w-full items-center gap-2 rounded-md border border-line bg-panel px-2.5 text-left text-[12px] text-muted transition-colors hover:border-line-strong hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-50"
    >
      <SearchIcon className="h-3.5 w-3.5 shrink-0 text-faint" aria-hidden="true" />
      <span className="min-w-0 flex-1 truncate">Search in repository…</span>
      <kbd className="shrink-0 rounded-sm border border-line bg-raised px-1 py-0.5 font-mono text-[10px] text-faint">
        {shortcutLabel('Mod+Shift+F')}
      </kbd>
    </button>
  );
}
