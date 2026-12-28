import React, { useEffect, useMemo, useRef, useState } from 'react';
import { ChevronDown, ChevronRight, Search } from 'lucide-react';
import { shortPath } from '../lib/format';
import type { FnRecord } from '../types/index';

export interface Crumb {
  id: string;
  label: string;
}

interface BreadcrumbBarProps {
  trail: Crumb[];
  onSelect?: (index: number) => void;
  /** All functions in the loaded scope, used by the current-function picker. */
  functions?: FnRecord[];
  /** Select another function from the picker. */
  onSelectFunction?: (id: string) => void;
}

type PickerMode = 'folder' | 'scope';

function folderOf(filePath: string): string {
  const normalized = String(filePath || '').replace(/\\/g, '/');
  const slash = normalized.lastIndexOf('/');
  return slash >= 0 ? normalized.slice(0, slash) : '.';
}

function folderLabel(folder: string): string {
  const parts = folder.split('/').filter(Boolean);
  return parts[parts.length - 1] || 'workspace';
}

function matches(fn: FnRecord, query: string): boolean {
  if (!query) return true;
  const haystack = [fn.name, fn.id, fn.module, fn.filePath, fn.className ?? '']
    .join(' ')
    .toLowerCase();
  return haystack.includes(query);
}

/**
 * Call-path breadcrumb. The current function is also a picker: it opens the
 * functions in the same folder or the whole scope, with a filter.
 */
export default function BreadcrumbBar({
  trail,
  onSelect,
  functions = [],
  onSelectFunction,
}: BreadcrumbBarProps) {
  const [open, setOpen] = useState(false);
  const [mode, setMode] = useState<PickerMode>('folder');
  const [query, setQuery] = useState('');
  const rootRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const currentCrumb = trail[trail.length - 1] ?? null;
  const currentFn = currentCrumb
    ? (functions.find((fn) => fn.id === currentCrumb.id) ?? null)
    : null;
  const folder = currentFn ? folderOf(currentFn.filePath) : '';
  const folderFunctions = useMemo(
    () => (currentFn ? functions.filter((fn) => folderOf(fn.filePath) === folder) : []),
    [currentFn, folder, functions]
  );

  const close = () => {
    setOpen(false);
    setQuery('');
  };

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: PointerEvent) => {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) close();
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') close();
    };
    document.addEventListener('pointerdown', onPointerDown);
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('pointerdown', onPointerDown);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, [open]);

  useEffect(() => {
    if (open) {
      const frame = window.requestAnimationFrame(() => searchRef.current?.focus());
      return () => window.cancelAnimationFrame(frame);
    }
    return undefined;
  }, [open]);

  const openPicker = () => {
    const hasFolderSiblings = folderFunctions.some((fn) => fn.id !== currentFn?.id);
    setMode(hasFolderSiblings ? 'folder' : 'scope');
    setQuery('');
    setOpen((current) => !current);
  };

  const pool = mode === 'folder' ? folderFunctions : functions;
  const needle = query.trim().toLowerCase();
  const visible = pool.filter(
    (fn) => fn.id !== currentFn?.id && matches(fn, needle)
  );

  return (
    <div ref={rootRef} className="relative min-w-0">
      <nav
        aria-label="Call path"
        className="no-scrollbar flex min-w-0 items-center gap-0.5 overflow-x-auto"
      >
        {trail.length === 0 ? (
          <span className="whitespace-nowrap px-1.5 py-1 font-mono text-[12.5px] text-faint">
            No function selected
          </span>
        ) : (
          trail.map((crumb, index) => {
            const current = index === trail.length - 1;
            const picker = current && currentFn && onSelectFunction;
            return (
              <React.Fragment key={`${crumb.id}-${index}`}>
                {index > 0 ? (
                  <ChevronRight className="h-3 w-3 shrink-0 text-faint" aria-hidden="true" />
                ) : null}
                <button
                  type="button"
                  onClick={() => {
                    if (picker) {
                      openPicker();
                      return;
                    }
                    onSelect?.(index);
                  }}
                  aria-current={current ? 'page' : undefined}
                  aria-haspopup={picker ? 'listbox' : undefined}
                  aria-expanded={picker ? open : undefined}
                  title={picker ? 'Pick another function in this folder or scope' : crumb.label}
                  className={`flex max-w-[190px] items-center gap-1 truncate rounded border px-1.5 py-1 font-mono text-[13px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                    current
                      ? 'border-accent/25 bg-accent/10 text-accent'
                      : 'border-transparent text-muted hover:bg-wash hover:text-ink'
                  }`}
                >
                  <span className="truncate">{crumb.label}</span>
                  {picker ? <ChevronDown className="h-3 w-3 shrink-0" aria-hidden="true" /> : null}
                </button>
              </React.Fragment>
            );
          })
        )}
      </nav>

      {open && currentFn ? (
        <div
          role="listbox"
          aria-label="Functions in this scope"
          className="absolute left-0 top-full z-[60] mt-1 w-[430px] max-w-[calc(100vw-24px)] border border-line-strong bg-panel shadow-2xl"
        >
          <div className="border-b border-line/70 p-2">
            <div className="flex items-baseline justify-between gap-2">
              <span className="text-[11px] font-semibold uppercase tracking-[0.14em] text-faint">
                Jump to function
              </span>
              <span className="truncate font-mono text-[11px] text-muted">
                {currentFn.name}()
              </span>
            </div>

            <div className="mt-1.5 flex rounded border border-line bg-bg p-0.5">
              <button
                type="button"
                onClick={() => setMode('folder')}
                aria-pressed={mode === 'folder'}
                className={`flex-1 px-2 py-1 text-[11px] transition-colors ${
                  mode === 'folder' ? 'bg-active text-ink' : 'text-muted hover:text-ink'
                }`}
                title={folder}
              >
                Folder {'\u00b7'} {folderFunctions.length}
              </button>
              <button
                type="button"
                onClick={() => setMode('scope')}
                aria-pressed={mode === 'scope'}
                className={`flex-1 px-2 py-1 text-[11px] transition-colors ${
                  mode === 'scope' ? 'bg-active text-ink' : 'text-muted hover:text-ink'
                }`}
              >
                Scope {'\u00b7'} {functions.length}
              </button>
            </div>

            <label className="relative mt-1.5 block">
              <Search
                className="pointer-events-none absolute left-2 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-faint"
                aria-hidden="true"
              />
              <input
                ref={searchRef}
                value={query}
                onChange={(event) => setQuery(event.target.value)}
                spellCheck={false}
                aria-label="Find a function"
                placeholder={
                  mode === 'folder' ? `Find in ${folderLabel(folder)}…` : 'Find in this scope…'
                }
                className="w-full rounded border border-line bg-panel py-1.5 pl-8 pr-2 font-mono text-[12px] text-ink outline-none placeholder:text-faint focus:border-accent/60"
              />
            </label>
          </div>

          <div className="max-h-[280px] overflow-y-auto p-1.5">
            {visible.length ? (
              visible.map((fn) => (
                <button
                  key={fn.id}
                  type="button"
                  role="option"
                  aria-selected={false}
                  onClick={() => {
                    onSelectFunction?.(fn.id);
                    close();
                  }}
                  className="flex w-full min-w-0 items-center gap-2 px-2 py-1.5 text-left transition-colors hover:bg-raised focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                >
                  <span className="min-w-0 flex-1 truncate font-mono text-[12px] text-ink">
                    {fn.name}()
                  </span>
                  {fn.className ? (
                    <span className="shrink-0 text-[10px] text-faint">{fn.className}</span>
                  ) : null}
                  <span className="shrink-0 font-mono text-[10px] text-faint">
                    {shortPath(fn.filePath, 2)}
                  </span>
                </button>
              ))
            ) : (
              <p className="px-2 py-4 text-[12px] text-muted">
                {query.trim()
                  ? `No function matches “${query.trim()}”.`
                  : 'No other functions in this view.'}
              </p>
            )}
          </div>
        </div>
      ) : null}
    </div>
  );
}
