import React, { useEffect, useRef, useState } from 'react';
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

/** Scrollable diff body with a visible slim scrollbar and a bottom fade hint. */
export default function DiffViewer({
  diffText,
  view = 'unified',
  emptyText = 'No diff stored for this change.',
  maxHeightClass = 'max-h-[min(46vh,300px)]',
  testId,
}: DiffViewerProps) {
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const [moreBelow, setMoreBelow] = useState(false);
  const stats = diffStats(diffText);

  const measure = () => {
    const node = scrollRef.current;
    if (!node) return;
    setMoreBelow(node.scrollHeight > node.clientHeight + 4 && node.scrollTop + node.clientHeight < node.scrollHeight - 4);
  };

  useEffect(() => {
    measure();
    const node = scrollRef.current;
    if (!node) return undefined;
    window.addEventListener('resize', measure);
    return () => window.removeEventListener('resize', measure);
  }, [diffText, view]);

  if (!stats.rows.length) {
    return <p className="p-3 font-mono text-[11px] text-faint">{emptyText}</p>;
  }

  return (
    <div className="relative mt-2 overflow-hidden rounded-lg border border-line bg-bg/60">
      <div
        ref={scrollRef}
        data-diff-scroll={testId || 'diff'}
        data-diff-view={view}
        onScroll={measure}
        className={`${maxHeightClass} overflow-y-auto overflow-x-auto overscroll-contain [scrollbar-color:rgb(var(--line-strong))_transparent] [scrollbar-width:thin]`}
      >
        {view === 'split' ? <SplitRows rows={stats.rows} /> : <UnifiedRows rows={stats.rows} />}
      </div>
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
