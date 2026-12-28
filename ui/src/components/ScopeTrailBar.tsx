/**
 * Top scope breadcrumb: Project > module > file > class > function.
 *
 * Each segment is a real jump target; the plus/minus buttons walk the same
 * five-level hierarchy one step at a time.
 */
import React from 'react';
import { ChevronRight, Minus, Plus } from 'lucide-react';
import type {
  BoundaryCrumb,
  ScopeBoundaryView,
  ScopeLevel,
} from '../scope/scopeBoundary';

interface ScopeTrailBarProps {
  boundary: ScopeBoundaryView | null;
  trail: BoundaryCrumb[];
  onSelect: (level: ScopeLevel, id: string) => void;
  onZoomOut: () => void;
  onZoomIn: () => void;
  canZoomOut: boolean;
  canZoomIn: boolean;
}

/** Renders the clickable hierarchy plus one-click zoom controls. */
export default function ScopeTrailBar({
  boundary,
  trail,
  onSelect,
  onZoomOut,
  onZoomIn,
  canZoomOut,
  canZoomIn,
}: ScopeTrailBarProps) {
  if (!boundary) return null;
  return (
    <div
      role="navigation"
      aria-label="Scope breadcrumb"
      data-scope-bar
      className="flex shrink-0 flex-wrap items-center gap-2 border-b border-line bg-panel/70 px-3 py-1.5"
    >
      <span className="text-[10px] font-semibold uppercase tracking-[0.14em] text-faint">
        Scope
      </span>
      <nav className="no-scrollbar flex min-w-0 flex-1 items-center gap-0.5 overflow-x-auto">
        {trail.map((crumb, index) => {
          const current = index === trail.length - 1;
          return (
            <React.Fragment key={`${crumb.level}:${crumb.id}`}>
              {index > 0 ? (
                <ChevronRight className="h-3 w-3 shrink-0 text-faint" aria-hidden="true" />
              ) : null}
              <button
                type="button"
                data-scope-crumb={crumb.level}
                aria-current={current ? 'page' : undefined}
                title={`${crumb.level}: ${crumb.id}`}
                onClick={() => onSelect(crumb.level, crumb.id)}
                className={`max-w-[220px] truncate rounded px-1.5 py-0.5 font-mono text-[11.5px] transition-colors focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50 ${
                  current
                    ? 'bg-active text-ink'
                    : 'text-muted hover:bg-raised hover:text-ink'
                }`}
              >
                {crumb.label}
              </button>
            </React.Fragment>
          );
        })}
      </nav>
      <span
        data-scope-counts
        className="shrink-0 font-mono text-[10px] text-faint"
        title="Internal nodes, inbound pins and outbound pins"
      >
        {boundary.functions.length} internal {'\u00b7'} {'\u2190'} {boundary.inbound.length}{' '}
        {'\u00b7'} {'\u2192'} {boundary.outbound.length}
      </span>
      <div className="flex shrink-0 items-center gap-0.5" role="group" aria-label="Scope zoom">
        <button
          type="button"
          data-scope-zoom="out"
          aria-label="Zoom out scope"
          title="Zoom out one scope level"
          disabled={!canZoomOut}
          onClick={onZoomOut}
          className="grid h-6 w-6 place-items-center rounded border border-line text-muted transition-colors hover:bg-raised hover:text-ink disabled:cursor-not-allowed disabled:opacity-40 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50"
        >
          <Minus className="h-3 w-3" aria-hidden="true" />
        </button>
        <button
          type="button"
          data-scope-zoom="in"
          aria-label="Zoom in scope"
          title="Zoom in one scope level"
          disabled={!canZoomIn}
          onClick={onZoomIn}
          className="grid h-6 w-6 place-items-center rounded border border-line text-muted transition-colors hover:bg-raised hover:text-ink disabled:cursor-not-allowed disabled:opacity-40 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50"
        >
          <Plus className="h-3 w-3" aria-hidden="true" />
        </button>
      </div>
    </div>
  );
}
