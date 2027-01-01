import React, { useMemo, useRef, useState } from 'react';
import { Keyboard, Search, X } from 'lucide-react';
import { SHORTCUT_CATALOG, shortcutLabel } from '../state/shortcuts';
import { useFocusTrap } from '../state/useFocusTrap';

interface ShortcutHelpDialogProps {
  open: boolean;
  onClose: () => void;
}

/** Dismissible keyboard-shortcut reference opened from Help or Mod+/. */
export default function ShortcutHelpDialog({ open, onClose }: ShortcutHelpDialogProps) {
  const dialogRef = useRef<HTMLDivElement>(null);
  const [query, setQuery] = useState('');
  useFocusTrap(dialogRef, open, onClose, { initialFocus: true, restoreFocus: true });

  const groups = useMemo(() => {
    const needle = query.trim().toLowerCase();
    const matches = SHORTCUT_CATALOG.filter(
      (entry) =>
        !needle ||
        `${entry.label} ${entry.group} ${entry.keys} ${shortcutLabel(entry.keys)}`
          .toLowerCase()
          .includes(needle)
    );
    const order = ['General', 'Windows', 'Navigation', 'Editor', 'Assistant', 'Terminal'] as const;
    return order
      .map((group) => ({ group, entries: matches.filter((entry) => entry.group === group) }))
      .filter((section) => section.entries.length > 0);
  }, [query]);

  if (!open) return null;

  return (
    <div
      className="fixed inset-0 z-[140] flex items-center justify-center bg-black/60 p-4 backdrop-blur-sm"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-label="Keyboard shortcuts"
        data-shortcut-help-dialog
        className="flex max-h-[80vh] w-full max-w-[640px] flex-col overflow-hidden rounded-xl border border-line-strong bg-surface shadow-2xl"
      >
        <header className="flex shrink-0 items-center gap-2 border-b border-line px-4 py-3">
          <span className="grid h-7 w-7 place-items-center rounded-lg border border-accent/35 bg-accent/10 text-accent">
            <Keyboard className="h-4 w-4" aria-hidden="true" />
          </span>
          <div className="min-w-0 flex-1">
            <h2 className="text-[13.5px] font-semibold text-ink">Keyboard shortcuts</h2>
            <p className="text-[11px] text-faint">Learn the fast path for every workspace action.</p>
          </div>
          <button
            type="button"
            aria-label="Close keyboard shortcuts"
            onClick={onClose}
            className="grid h-7 w-7 place-items-center rounded-md text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            <X className="h-4 w-4" aria-hidden="true" />
          </button>
        </header>
        <label className="relative mx-4 mt-3 block shrink-0">
          <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-faint" aria-hidden="true" />
          <input
            type="search"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder="Filter shortcuts…"
            aria-label="Filter shortcuts"
            className="h-8 w-full rounded-md border border-line bg-panel pl-8 pr-3 text-[12px] text-ink placeholder:text-faint focus:border-accent/60 focus:outline-none focus:ring-1 focus:ring-accent/20"
          />
        </label>
        <div className="min-h-0 flex-1 overflow-y-auto px-4 py-3 [scrollbar-width:thin]">
          {groups.length === 0 ? (
            <p className="py-8 text-center text-[12px] text-faint">No shortcuts match this filter.</p>
          ) : (
            <div className="grid gap-4 sm:grid-cols-2">
              {groups.map(({ group, entries }) => (
                <section key={group} data-shortcut-group={group}>
                  <h3 className="mb-1.5 font-mono text-[10px] uppercase tracking-[0.1em] text-faint">
                    {group}
                  </h3>
                  <ul className="space-y-1">
                    {entries.map((entry) => (
                      <li
                        key={entry.id}
                        className="flex items-center justify-between gap-3 rounded-md px-2 py-1.5 text-[12px] text-ink hover:bg-raised/70"
                      >
                        <span className="min-w-0">{entry.label}</span>
                        <kbd className="shrink-0 rounded border border-line bg-panel px-1.5 py-0.5 font-mono text-[10.5px] text-muted">
                          {shortcutLabel(entry.keys)}
                        </kbd>
                      </li>
                    ))}
                  </ul>
                </section>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
