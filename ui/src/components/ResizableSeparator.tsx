import React from 'react';
import type { ResizableWidthHandlers } from './useResizableWidth';

interface ResizableSeparatorProps extends ResizableWidthHandlers {
  label: string;
  value: number;
  min: number;
  max: number;
  /** Extra data-* markers used by tests and styling hooks. */
  dataAttributes?: Record<string, string>;
}

/** Visible-on-hover/focus vertical separator between a side panel and its pane. */
export default function ResizableSeparator({
  label,
  value,
  min,
  max,
  dataAttributes,
  ...handlers
}: ResizableSeparatorProps) {
  return (
    <div
      role="separator"
      aria-orientation="vertical"
      aria-label={label}
      aria-valuemin={min}
      aria-valuemax={max}
      aria-valuenow={Math.round(value)}
      title="Drag or use arrow keys to resize; double-click to reset"
      tabIndex={0}
      {...dataAttributes}
      {...handlers}
      className="group relative z-10 -ml-1 flex w-2 shrink-0 cursor-col-resize touch-none select-none items-stretch justify-center self-stretch bg-transparent focus-visible:outline-none"
    >
      <span
        aria-hidden="true"
        className="pointer-events-none w-[2px] rounded-full bg-line transition-colors group-hover:bg-accent group-focus-visible:bg-accent group-active:bg-accent"
      />
    </div>
  );
}
