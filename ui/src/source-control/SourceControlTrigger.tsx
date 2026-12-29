import React from 'react';
import { GitBranch } from 'lucide-react';

interface SourceControlTriggerProps {
  count: number;
  active: boolean;
  disabled?: boolean;
  onToggle: () => void;
}

/** Bottom status-bar entry that opens the Source Control overlay drawer. */
export default function SourceControlTrigger({
  count,
  active,
  disabled = false,
  onToggle,
}: SourceControlTriggerProps) {
  return (
    <button
      type="button"
      data-source-control-trigger
      aria-label="Source Control"
      aria-pressed={active}
      disabled={disabled}
      onClick={onToggle}
      title={disabled ? 'Open a project first' : 'Open Source Control'}
      className={`inline-flex shrink-0 items-center gap-1.5 rounded border px-1.5 py-0.5 text-[10.5px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40 ${
        active
          ? 'border-accent/50 bg-accent/15 text-accent'
          : 'border-line bg-surface text-muted hover:border-line-strong hover:text-ink'
      }`}
    >
      <GitBranch className="h-3 w-3" aria-hidden="true" />
      Source Control
      <span
        data-source-control-count
        className={`ml-0.5 min-w-[16px] rounded-full px-1 text-center font-mono text-[9.5px] leading-4 ${
          count > 0 ? 'bg-accent/20 text-accent' : 'bg-raised text-faint'
        }`}
      >
        {count}
      </span>
    </button>
  );
}
