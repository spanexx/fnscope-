import React, { useEffect, useMemo, useRef, useState } from 'react';
import { Check, ChevronDown, Clock, Loader2, Search, Shield, Trash2 } from 'lucide-react';
import Badge from './Badge';
import { formatCount } from '../lib/format';
import { formatGeneratedAt } from '../graph/graph';
import { workspaceLabel } from '../scope/workspaceIdentity';
import { useFocusTrap } from '../state/useFocusTrap';
import type { ScopeDescriptor } from '../types/index';

interface ScopeSwitcherProps {
  scopes: ScopeDescriptor[];
  activeScope: ScopeDescriptor | null;
  onSelect: (scopeId: string) => void;
  onRemove?: (scope: ScopeDescriptor) => void;
  removingId?: string | null;
  disabled?: boolean;
}

/** Scope popover: every card reports real counts, availability and invoke mode. */
export default function ScopeSwitcher({
  scopes,
  activeScope,
  onSelect,
  onRemove,
  removingId = null,
  disabled = false,
}: ScopeSwitcherProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const rootRef = useRef<HTMLDivElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);

  const close = () => {
    setOpen(false);
    setQuery('');
  };

  const filteredScopes = useMemo(() => {
    const needle = query.trim().toLowerCase();
    if (!needle) return scopes;
    return scopes.filter((scope) => {
      const languages = scope.languages.map((language) => language.name).join(' ');
      return [scope.label, scope.id, scope.note, scope.rootDir, languages]
        .join(' ')
        .toLowerCase()
        .includes(needle);
    });
  }, [query, scopes]);

  useFocusTrap(menuRef, open, close, { initialFocus: true, restoreFocus: true });

  useEffect(() => {
    if (!open) return;
    const handlePointerDown = (event: PointerEvent) => {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) close();
    };
    document.addEventListener('pointerdown', handlePointerDown);
    return () => document.removeEventListener('pointerdown', handlePointerDown);
  }, [open]);

  // `disabled` is the not-yet-ready signal from the shell; an empty list after load is a real state.
  const emptyLabel = disabled ? 'Loading folders\u2026' : 'No folders yet';
  const label = activeScope ? workspaceLabel(activeScope) : scopes.length ? 'Select folder' : emptyLabel;

  return (
    <div ref={rootRef} className="relative shrink-0">
      <button
        type="button"
        onClick={() => setOpen((current) => !current)}
        disabled={disabled || scopes.length === 0}
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-label={activeScope ? `Project folder: ${workspaceLabel(activeScope)}. Switch folder` : label}
        className="flex h-6 items-center gap-1 rounded px-1.5 text-left text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-60"
      >
        <span className="h-1 w-1 shrink-0 rounded-full bg-accent" aria-hidden="true" />
        <span className="max-w-[132px] truncate text-[11.5px] font-medium">{label}</span>
        <ChevronDown className="h-2.5 w-2.5 shrink-0 text-faint" aria-hidden="true" />
      </button>

      {open ? (
        <div
          ref={menuRef}
          role="dialog"
          aria-label="Switch folder"
          className="absolute left-0 top-full z-50 mt-2 flex max-h-[min(75vh,560px)] w-[390px] max-w-[calc(100vw-24px)] flex-col rounded-lg border border-line-strong bg-panel shadow-2xl"
        >
          <div className="shrink-0 border-b border-line/70 p-2">
            <div className="px-2 pb-2 pt-1 font-mono text-[11px] font-semibold uppercase tracking-[0.14em] text-muted">
              Project folders
            </div>
            <label className="relative block">
              <Search className="pointer-events-none absolute left-2 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-faint" aria-hidden="true" />
              <input
                value={query}
                onChange={(event) => setQuery(event.target.value)}
                autoFocus
                spellCheck={false}
                aria-label="Find a folder"
                placeholder="Find a folder…"
                className="w-full rounded-md border border-line bg-bg py-1.5 pl-8 pr-2 font-mono text-[12px] text-ink outline-none placeholder:text-faint focus:border-accent/60"
              />
            </label>
          </div>

          <div className="min-h-0 flex-1 space-y-1.5 overflow-y-auto p-2">
            {filteredScopes.map((scope) => {
              const active = scope.id === activeScope?.id;
              const removing = removingId === scope.id;
              return (
                <div
                  key={scope.id}
                  role="button"
                  tabIndex={scope.available ? 0 : -1}
                  aria-disabled={!scope.available}
                  onClick={() => {
                    if (!scope.available) return;
                    onSelect(scope.id);
                    setOpen(false);
                  }}
                  onKeyDown={(event) => {
                    if (!scope.available) return;
                    if (event.key === 'Enter' || event.key === ' ') {
                      event.preventDefault();
                      onSelect(scope.id);
                      setOpen(false);
                    }
                  }}
                  title={scope.available ? scope.note || scope.rootDir : scope.error || 'Folder unavailable'}
                  className={`w-full rounded-lg border p-2.5 text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                    active
                      ? 'border-accent/40 bg-accent/[0.07]'
                      : 'border-line bg-panel hover:border-line-strong'
                  } ${scope.available ? 'cursor-pointer' : 'cursor-not-allowed opacity-60'}`}
                >
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0">
                      <div className="flex items-center gap-1.5">
                        <span className="truncate text-[14px] font-medium text-ink">{workspaceLabel(scope)}</span>
                        {active ? <Check className="h-3 w-3 shrink-0 text-accent" aria-hidden="true" /> : null}
                      </div>
                      <div className="mt-0.5 truncate text-[12px] text-muted">
                        {scope.note || scope.rootDir || 'No note'}
                      </div>
                    </div>
                    <div className="flex shrink-0 items-center gap-1">
                      <Badge tone={scope.available ? 'ok' : 'err'}>
                        {scope.available ? 'ready' : 'unavailable'}
                      </Badge>
                      {scope.removable && onRemove ? (
                        <button
                          type="button"
                          aria-label={`Remove ${workspaceLabel(scope)}`}
                          title="Remove this project from the SQLite index; its files stay on disk"
                          disabled={removing}
                          onClick={(event) => {
                            event.stopPropagation();
                            onRemove(scope);
                          }}
                          className="grid h-6 w-6 place-items-center rounded text-muted hover:bg-err/10 hover:text-err focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:opacity-50"
                        >
                          {removing ? (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
                          ) : (
                            <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                          )}
                        </button>
                      ) : null}
                    </div>
                  </div>
                  <div className="mt-2 flex flex-wrap items-center gap-1">
                    <span className="font-mono text-[11px] text-faint">
                      {formatCount(scope.functionCount)} fns {'\u00b7'} {formatCount(scope.fileCount)} files
                    </span>
                    {scope.languages.slice(0, 4).map((language) => (
                      <span
                        key={language.name}
                        className="rounded border border-line-strong bg-bg px-1 py-0.5 text-[11px] text-muted"
                      >
                        {language.name}{' '}
                        <span className="text-faint">{formatCount(language.count)}</span>
                      </span>
                    ))}
                    {scope.languages.length > 4 ? (
                      <span className="rounded border border-line-strong px-1 py-0.5 text-[11px] text-faint">
                        +{scope.languages.length - 4}
                      </span>
                    ) : null}
                  </div>
                  <div className="mt-2 flex items-center gap-1 text-[11.5px] text-faint">
                    <Clock className="h-2.5 w-2.5 shrink-0" aria-hidden="true" />
                    <span className="truncate" title={scope.generatedAt || 'generatedAt unknown'}>
                      scanned {scope.generatedAt ? formatGeneratedAt(scope.generatedAt) : 'unknown'}
                      {' \u00b7 '}root {scope.rootDir || 'unknown'}
                    </span>
                  </div>
                  {scope.error ? (
                    <p className="mt-1 break-words font-mono text-[11.5px] text-err">{scope.error}</p>
                  ) : null}
                </div>
              );
            })}
            {filteredScopes.length === 0 ? (
              <p className="px-2 py-4 text-[12px] text-muted">
                No folder matches “{query.trim()}”.
              </p>
            ) : null}
          </div>

          <div className="shrink-0 border-t border-line/70 p-2">
            <div className="flex items-start gap-2 rounded-md border border-line bg-bg px-2.5 py-2 text-[12px] leading-4 text-muted">
              <Shield className="mt-0.5 h-3 w-3 shrink-0 text-ok" aria-hidden="true" />
              <span>
                Each project folder is its own workspace. Switching swaps the explorer,
                breadcrumb, canvas and sandbox; files stay on disk, with no cross-folder edges.
              </span>
            </div>
          </div>
        </div>
      ) : null}
    </div>
  );
}
