import React, { useEffect, useRef, useState } from 'react';
import { BookOpen, Braces, Columns2, Network, Share2 } from 'lucide-react';
import IconButton from './IconButton';
import type { ViewId } from '../types/index';

const OPTIONS: { id: ViewId; label: string; Icon: typeof BookOpen }[] = [
  { id: 'story', label: 'Story', Icon: BookOpen },
  { id: 'map', label: '1-Hop', Icon: Share2 },
  { id: 'split', label: 'Split', Icon: Columns2 },
  { id: 'raw', label: 'Raw', Icon: Braces },
  { id: 'node', label: 'Node', Icon: Network },
];

interface ViewSwitcherProps {
  view: ViewId;
  onChange: (view: ViewId) => void;
}

/** Single compact view menu; digit shortcuts 1-5 mirror the same order. */
export default function ViewSwitcher({ view, onChange }: ViewSwitcherProps) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const active = OPTIONS.find((option) => option.id === view) ?? OPTIONS[0];

  useEffect(() => {
    if (!open) return;
    const closeOnPointer = (event: PointerEvent) => {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) setOpen(false);
    };
    const closeOnEscape = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      // The menu is the top layer; Escape must not also close a docked drawer.
      event.stopPropagation();
      setOpen(false);
    };
    document.addEventListener('pointerdown', closeOnPointer);
    document.addEventListener('keydown', closeOnEscape);
    return () => {
      document.removeEventListener('pointerdown', closeOnPointer);
      document.removeEventListener('keydown', closeOnEscape);
    };
  }, [open]);

  return (
    <div ref={rootRef} className="relative shrink-0">
      <IconButton
        label={`Canvas view: ${active.label}. Switch view`}
        aria-haspopup="menu"
        aria-expanded={open}
        active={open}
        onClick={() => setOpen((current) => !current)}
      >
        <active.Icon className="h-4 w-4" aria-hidden="true" />
      </IconButton>
      {open ? (
        <div
          role="menu"
          aria-label="Canvas view"
          className="absolute right-0 top-full z-50 mt-2 w-40 rounded-lg border border-line-strong bg-panel p-1 shadow-2xl"
        >
          {OPTIONS.map(({ id, label, Icon }, index) => {
            const selected = view === id;
            return (
              <button
                key={id}
                type="button"
                role="menuitemradio"
                aria-checked={selected}
                onClick={() => {
                  onChange(id);
                  setOpen(false);
                }}
                className={`flex w-full items-center gap-2 rounded px-2 py-1.5 text-left text-[13px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                  selected ? 'bg-active text-ink' : 'text-muted hover:bg-raised hover:text-ink'
                }`}
              >
                <Icon className="h-3.5 w-3.5" aria-hidden="true" />
                <span className="flex-1">{label}</span>
                <kbd className="font-mono text-[11px] text-faint">{index + 1}</kbd>
              </button>
            );
          })}
        </div>
      ) : null}
    </div>
  );
}
