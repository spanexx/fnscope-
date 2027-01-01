import React from 'react';
import { GitBranch } from 'lucide-react';
import { SOURCE_CONTROL_SHORTCUT, shortcutLabel, shortcutTitle } from '../state/shortcuts';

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
  const label =
    count > 0
      ? `Source Control (${count} changed) · ${shortcutLabel(SOURCE_CONTROL_SHORTCUT)}`
      : `Source Control · ${shortcutLabel(SOURCE_CONTROL_SHORTCUT)}`;
  const title = disabled
    ? 'Open a project first'
    : shortcutTitle(
        count > 0 ? `Open Source Control · ${count} changed` : 'Open Source Control',
        SOURCE_CONTROL_SHORTCUT
      );
  return (
    <button
      type="button"
      data-source-control-trigger
      aria-label={label}
      aria-pressed={active}
      disabled={disabled}
      onClick={onToggle}
      title={title}
      className={`inline-flex h-[22px] w-[22px] shrink-0 items-center justify-center rounded border transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40 ${
        active
          ? 'border-accent/50 bg-accent/15 text-accent'
          : 'border-line bg-surface text-muted hover:border-line-strong hover:text-ink'
      }`}
    >
      <GitBranch className="h-3 w-3" aria-hidden="true" />
    </button>
  );
}
