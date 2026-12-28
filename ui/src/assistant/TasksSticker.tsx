import { useEffect, useRef, useState } from 'react';
import { Check, Loader2, Sparkles, Square, X } from 'lucide-react';
import type { ScopeTask } from './agentEvents';
import { useStickerDrag } from './stickerDrag';

/**
 * Persistent tasks sticker: a compact tab on the assistant panel's left edge
 * (or the viewport's right edge while the panel is closed) that opens the live
 * task list without taking canvas space.
 *
 * It stays mounted while the task list has entries, so the state survives
 * streaming updates and turn transitions instead of flashing for one second.
 */
export default function TasksSticker({
  tasks,
  panelOpen,
  panelWidth = 0,
  rightClearance = 0,
  inline = false,
}: {
  tasks: readonly ScopeTask[];
  panelOpen: boolean;
  panelWidth?: number;
  /** Right-side space reserved for an open inspector/file-editor drawer. */
  rightClearance?: number;
  /** Render inside a floating or pop-out assistant panel. */
  inline?: boolean;
}) {
  const [expanded, setExpanded] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const { layout, dragHandlers } = useStickerDrag({
    storageKey: 'tasks',
    inline,
    panelOpen,
    panelWidth,
    defaultTop: 128,
    rightClearance,
  });
  const done = tasks.filter((task) => task.status === 'completed').length;
  const working = tasks.some((task) => task.status === 'in_progress');

  // Dismiss the popover on an outside click so it never traps the canvas.
  useEffect(() => {
    if (!expanded) return;
    const onPointer = (event: MouseEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) setExpanded(false);
    };
    window.addEventListener('mousedown', onPointer);
    return () => window.removeEventListener('mousedown', onPointer);
  }, [expanded]);

  if (!tasks.length) return null;
  // Collapsed, the sticker is the whole surface: never any task text. Edge
  // placement docks to the panel's outer edge (or viewport right); inline
  // placement pins it inside a floating or pop-out panel's left edge.
  return (
    <div
      ref={rootRef}
      data-tasks-sticker={panelOpen ? 'docked' : 'floating'}
      data-tasks-sticker-placement={layout.placement}
      style={layout.style}
      className={layout.rootClass}
    >
      {expanded ? (
        <section
          id="tasks-sticker-list"
          aria-label="Current tasks"
          className={`${layout.panelClass} w-64 rounded-lg border border-line bg-panel/95 shadow-lg backdrop-blur`}
        >
          <div className="flex items-center gap-1.5 border-b border-line/70 px-2 py-1.5">
            <span className="text-[10px] font-semibold uppercase tracking-[0.08em] text-muted">
              Active Tasks
            </span>
            {working ? (
              <span className="rounded-full border border-ok/40 bg-ok/10 px-1.5 py-px text-[9px] font-medium text-ok">
                Live
              </span>
            ) : null}
            <button
              type="button"
              onClick={() => setExpanded(false)}
              aria-label="Close tasks"
              title="Close tasks"
              className="ml-auto shrink-0 rounded p-0.5 text-faint hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50"
            >
              <X className="h-3 w-3" aria-hidden="true" />
            </button>
          </div>
          <ul className="max-h-56 space-y-1 overflow-y-auto overscroll-contain px-2 py-1.5">
            {tasks.map((task) => (
              <li key={task.id} className="flex min-w-0 items-start gap-1.5 text-[11.5px] leading-[1.45]">
                {task.status === 'completed' ? (
                  <Check className="mt-0.5 h-3 w-3 shrink-0 text-ok" aria-hidden="true" />
                ) : task.status === 'in_progress' ? (
                  <Loader2 className="mt-0.5 h-3 w-3 shrink-0 animate-spin text-accent" aria-hidden="true" />
                ) : (
                  <Square className="mt-0.5 h-3 w-3 shrink-0 text-faint" aria-hidden="true" />
                )}
                <span
                  className={
                    task.status === 'completed'
                      ? 'min-w-0 break-words text-faint line-through'
                      : 'min-w-0 break-words text-muted'
                  }
                >
                  {task.title}
                </span>
              </li>
            ))}
          </ul>
          <p className="border-t border-line/70 px-2 py-1 font-mono text-[9px] text-faint">
            {tasks.length} tasks · {done} done
          </p>
        </section>
      ) : null}
      <button
        type="button"
        {...dragHandlers}
        onClick={() => setExpanded((current) => !current)}
        aria-expanded={expanded}
        aria-controls="tasks-sticker-list"
        aria-label={expanded ? 'Hide tasks' : 'Show tasks'}
        title={`${done}/${tasks.length} tasks · drag to move`}
        className={`${layout.buttonClass} inline-flex shrink-0 items-center gap-1 border border-line bg-panel/95 px-1.5 py-1 text-[10px] font-medium uppercase tracking-[0.06em] text-muted shadow-md backdrop-blur transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${layout.draggable ? 'cursor-grab touch-none select-none active:cursor-grabbing' : ''}`}
      >
        <Sparkles className="h-3 w-3 shrink-0 text-accent" aria-hidden="true" />
        <span>Tasks</span>
        <span
          aria-hidden="true"
          className={`h-1.5 w-1.5 shrink-0 rounded-full ${
            working ? 'animate-pulse bg-accent motion-reduce:animate-none' : 'bg-ok'
          }`}
        />
      </button>
    </div>
  );
}
