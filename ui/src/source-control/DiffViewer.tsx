import React, { useCallback, useEffect, useRef, useState } from 'react';
import { ChevronLeft, ChevronRight } from 'lucide-react';
import { buildSplitRows, diffStats, type DiffRow } from './diffModel';

interface DiffViewerProps {
  /** Unified diff text stored by the ledger. */
  diffText?: string;
  /** `unified` keeps one gutter; `split` pairs deletions and additions. */
  view?: 'unified' | 'split';
  /** Empty-state copy. */
  emptyText?: string;
  /** Bounded max-height class supplied by the host (popover vs drawer). */
  maxHeightClass?: string;
  /** Optional websocket-like marker for tests. */
  testId?: string;
  /** Fill the host pane's remaining width and height instead of using maxHeightClass. */
  fill?: boolean;
}

function rowTone(row: DiffRow): string {
  if (row.type === 'add') return 'border-l-2 border-ok/70 bg-ok/10 text-ok';
  if (row.type === 'del') return 'border-l-2 border-err/70 bg-err/10 text-err';
  if (row.type === 'meta') return 'border-l-2 border-transparent bg-accent/5 text-accent';
  return 'border-l-2 border-transparent text-muted';
}

function gutter(row: DiffRow | null, side: 'left' | 'right'): string {
  if (!row || row.type === 'meta') return '';
  const line = side === 'left' ? row.oldLine : row.newLine;
  return line === null ? '' : String(line);
}

function UnifiedRows({ rows }: { rows: DiffRow[] }) {
  return (
    <div className="min-w-max font-mono text-[11px] leading-5">
      {rows.map((row, index) => (
        <div
          key={index}
          data-diff-row={row.type}
          className={`flex min-w-max items-start whitespace-pre ${rowTone(row)}`}
        >
          <span className="w-9 shrink-0 select-none pr-2 text-right text-[10px] text-faint">
            {row.type === 'del' || row.type === 'ctx' ? row.oldLine ?? '' : ''}
          </span>
          <span className="w-9 shrink-0 select-none pr-2 text-right text-[10px] text-faint">
            {row.type === 'add' || row.type === 'ctx' ? row.newLine ?? '' : ''}
          </span>
          <span className="w-4 shrink-0 select-none text-center opacity-80">
            {row.type === 'add' ? '+' : row.type === 'del' ? '-' : row.type === 'meta' ? '' : ' '}
          </span>
          <span className="pr-4">{row.text || ' '}</span>
        </div>
      ))}
    </div>
  );
}

function SplitRows({ rows }: { rows: DiffRow[] }) {
  const split = buildSplitRows(rows);
  return (
    <div className="grid w-max min-w-full grid-cols-2 font-mono text-[11px] leading-5">
      {split.map((pair, index) => {
        if (pair.left?.type === 'meta' || pair.right?.type === 'meta') {
          const text = (pair.left ?? pair.right)?.text ?? '';
          return (
            <div
              key={index}
              className="col-span-2 min-w-max whitespace-pre bg-accent/5 px-2 text-accent"
            >
              {text}
            </div>
          );
        }
        const sides = [pair.left, pair.right] as const;
        return sides.map((side, sideIndex) => (
          <div
            key={`${index}:${sideIndex}`}
            data-diff-row={side?.type ?? 'empty'}
            data-diff-side={sideIndex === 0 ? 'left' : 'right'}
            className={`flex min-w-[280px] items-start border-r border-line/40 whitespace-pre ${
              side ? rowTone(side) : 'border-l-2 border-transparent'
            }`}
          >
            <span className="w-8 shrink-0 select-none pr-2 text-right text-[10px] text-faint">
              {gutter(side, sideIndex === 0 ? 'left' : 'right')}
            </span>
            <span className="w-3 shrink-0 select-none text-center opacity-80">
              {side?.type === 'add' ? '+' : side?.type === 'del' ? '-' : ' '}
            </span>
            <span className="pr-3">{side ? side.text || ' ' : ''}</span>
          </div>
        ));
      })}
    </div>
  );
}

/**
 * Scrollable diff body with hidden native horizontal scrollbar, overlay
 * edge-scroll arrows and a bottom fade hint. `fill` grows into the host pane.
 */
export default function DiffViewer({
  diffText,
  view = 'unified',
  emptyText = 'No diff stored for this change.',
  maxHeightClass = 'max-h-[min(46vh,300px)]',
  testId,
  fill = false,
}: DiffViewerProps) {
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const [moreBelow, setMoreBelow] = useState(false);
  const [canLeft, setCanLeft] = useState(false);
  const [canRight, setCanRight] = useState(false);
  const stats = diffStats(diffText);

  const measure = useCallback(() => {
    const node = scrollRef.current;
    if (!node) return;
    setMoreBelow(
      node.scrollHeight > node.clientHeight + 4 &&
        node.scrollTop + node.clientHeight < node.scrollHeight - 4
    );
    setCanLeft(node.scrollLeft > 2);
    setCanRight(node.scrollLeft + node.clientWidth < node.scrollWidth - 2);
  }, []);

  useEffect(() => {
    measure();
    const node = scrollRef.current;
    if (!node) return undefined;
    window.addEventListener('resize', measure);
    let observer: ResizeObserver | undefined;
    if (typeof ResizeObserver !== 'undefined') {
      observer = new ResizeObserver(measure);
      observer.observe(node);
      if (node.firstElementChild) observer.observe(node.firstElementChild);
    }
    const frame =
      typeof requestAnimationFrame === 'function' ? requestAnimationFrame(measure) : null;
    return () => {
      window.removeEventListener('resize', measure);
      observer?.disconnect();
      if (frame !== null && typeof cancelAnimationFrame === 'function') {
        cancelAnimationFrame(frame);
      }
    };
  }, [diffText, view, fill, measure]);

  const scrollByDirection = (direction: -1 | 1) => {
    const node = scrollRef.current;
    if (!node) return;
    const step = Math.max(120, Math.round(node.clientWidth * 0.6));
    if (typeof node.scrollBy === 'function') {
      node.scrollBy({ left: direction * step, behavior: 'smooth' });
    } else {
      node.scrollLeft += direction * step;
    }
  };

  if (!stats.rows.length) {
    return (
      <p
        className={
          fill
            ? 'mt-2 flex min-h-0 flex-1 items-start rounded-lg border border-line bg-bg/60 p-3 font-mono text-[11px] text-faint'
            : 'p-3 font-mono text-[11px] text-faint'
        }
      >
        {emptyText}
      </p>
    );
  }

  return (
    <div
      className={`relative mt-2 overflow-hidden rounded-lg border border-line bg-bg/60 ${
        fill ? 'flex min-h-0 min-w-0 flex-1 flex-col' : ''
      }`}
    >
      <div
        ref={scrollRef}
        data-diff-scroll={testId || 'diff'}
        data-source-control-diff={testId === 'source-control-diff' ? 'true' : undefined}
        data-diff-view={view}
        onScroll={measure}
        className={`${
          fill ? 'min-h-0 flex-1' : maxHeightClass
        } overflow-y-auto overflow-x-auto overscroll-contain [scrollbar-width:none] [-ms-overflow-style:none] [&::-webkit-scrollbar]:hidden`}
      >
        {view === 'split' ? <SplitRows rows={stats.rows} /> : <UnifiedRows rows={stats.rows} />}
      </div>
      {canLeft ? (
        <button
          type="button"
          data-diff-scroll-left
          aria-label="Scroll diff left"
          title="Scroll diff left"
          onClick={() => scrollByDirection(-1)}
          className="absolute left-1 top-1/2 z-10 grid h-7 w-7 -translate-y-1/2 place-items-center rounded-full border border-line-strong bg-surface/95 text-ink shadow-lg backdrop-blur transition-colors hover:bg-raised focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
        >
          <ChevronLeft className="h-4 w-4" aria-hidden="true" />
        </button>
      ) : null}
      {canRight ? (
        <button
          type="button"
          data-diff-scroll-right
          aria-label="Scroll diff right"
          title="Scroll diff right"
          onClick={() => scrollByDirection(1)}
          className="absolute right-1 top-1/2 z-10 grid h-7 w-7 -translate-y-1/2 place-items-center rounded-full border border-line-strong bg-surface/95 text-ink shadow-lg backdrop-blur transition-colors hover:bg-raised focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
        >
          <ChevronRight className="h-4 w-4" aria-hidden="true" />
        </button>
      ) : null}
      {moreBelow ? (
        <div
          data-diff-fade
          aria-hidden="true"
          className="pointer-events-none absolute inset-x-0 bottom-0 h-5 bg-gradient-to-t from-bg to-transparent"
        />
      ) : null}
    </div>
  );
}
