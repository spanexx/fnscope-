/**
 * Collapsed cross-boundary callers and callees rendered as canvas pins.
 *
 * A pin names the external module and edge count; opening it lists the real
 * `caller -> target @ file:line` rows and offers source peek and focus jump.
 */
import React, { useEffect, useMemo, useRef, useState } from 'react';
import { ArrowRight, Eye, Maximize2, X } from 'lucide-react';
import { fetchFilePeek } from '../api';
import type { FilePeekView, ScopeDescriptor } from '../types/index';
import type {
  BoundaryEdgeView,
  BoundaryGroupView,
  ScopeBoundaryView,
} from '../scope/scopeBoundary';

type Side = 'inbound' | 'outbound';

interface BoundaryPinsProps {
  boundary: ScopeBoundaryView;
  scope?: ScopeDescriptor | null;
  onFocus?: (level: 'function', id: string) => void;
}

function pinLabel(side: Side, count: number): string {
  return side === 'inbound'
    ? `\u2190 ${count} external caller${count === 1 ? '' : 's'}`
    : `\u2192 ${count} external callee${count === 1 ? '' : 's'}`;
}

function groupTitle(group: BoundaryGroupView): string {
  return `${group.module || 'external'} \u00b7 ${group.count}`;
}

/** One pin stack plus its grouped edge popover. */
function PinSide({
  side,
  count,
  groups,
  scope,
  onFocus,
  align,
}: {
  side: Side;
  count: number;
  groups: BoundaryGroupView[];
  scope?: ScopeDescriptor | null;
  onFocus?: (level: 'function', id: string) => void;
  align: 'left' | 'right';
}) {
  const [open, setOpen] = useState(false);
  const [peek, setPeek] = useState<FilePeekView | null>(null);
  const [peekError, setPeekError] = useState<string | null>(null);
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return undefined;
    const onPointerDown = (event: PointerEvent) => {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) {
        setOpen(false);
        setPeek(null);
        setPeekError(null);
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        setPeek(null);
        setPeekError(null);
        setOpen(false);
      }
    };
    document.addEventListener('pointerdown', onPointerDown);
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('pointerdown', onPointerDown);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, [open]);

  if (count === 0) return null;

  const openPeek = async (edge: BoundaryEdgeView) => {
    if (!scope || !edge.file) return;
    setPeekError(null);
    try {
      setPeek(await fetchFilePeek(scope, edge.file, edge.line || 1));
    } catch (error) {
      setPeekError(error instanceof Error ? error.message : String(error));
    }
  };

  const externalId = (edge: BoundaryEdgeView) =>
    side === 'inbound' ? edge.fromId : edge.toId;

  return (
    <div
      ref={rootRef}
      className={`absolute top-1/2 z-20 -translate-y-1/2 ${
        align === 'left' ? 'left-2' : 'right-2'
      }`}
    >
      <button
        type="button"
        data-boundary-pin={side}
        aria-expanded={open}
        aria-label={pinLabel(side, count)}
        onPointerDown={(event) => event.stopPropagation()}
        onClick={() => {
          setOpen((current) => !current);
          setPeek(null);
          setPeekError(null);
        }}
        className="rounded border border-warn/40 bg-panel/95 px-2 py-1 font-mono text-[10.5px] text-warn shadow-lg transition-colors hover:bg-warn/10 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
      >
        {pinLabel(side, count)}
      </button>
      {open ? (
        <div
          role="dialog"
          aria-label={`${side} boundary edges`}
          onPointerDown={(event) => event.stopPropagation()}
          className={`absolute top-full mt-1 max-h-[56vh] w-[360px] overflow-y-auto overscroll-contain rounded border border-line-strong bg-panel p-2 shadow-2xl ${
            align === 'left' ? 'left-0' : 'right-0'
          }`}
        >
          {peek || peekError ? (
            <div>
              <div className="flex items-center gap-2 border-b border-line pb-1.5">
                <span className="min-w-0 flex-1 truncate font-mono text-[10px] text-muted">
                  {peek ? `${peek.path}:${peek.line}` : 'Source peek'}
                </span>
                <button
                  type="button"
                  aria-label="Back to boundary edges"
                  onClick={() => {
                    setPeek(null);
                    setPeekError(null);
                  }}
                  className="rounded p-0.5 text-faint hover:text-ink focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50"
                >
                  <X className="h-3 w-3" aria-hidden="true" />
                </button>
              </div>
              {peekError ? (
                <p className="p-2 text-[11px] text-err">{peekError}</p>
              ) : (
                <pre className="max-h-[46vh] overflow-auto whitespace-pre p-1.5 font-mono text-[10px] leading-4 text-muted">
                  {(peek?.text ?? '').split('\n').map((line, index) => (
                    <div
                      key={index}
                      className={
                        peek && index + 1 === peek.line
                          ? 'rounded bg-accent/15 text-ink'
                          : undefined
                      }
                    >
                      {line || ' '}
                    </div>
                  ))}
                </pre>
              )}
            </div>
          ) : (
            groups.map((group) => (
              <section key={`${side}:${group.module}`} className="mb-2 last:mb-0">
                <h4 className="mb-1 font-mono text-[9.5px] uppercase tracking-[0.12em] text-faint">
                  {groupTitle(group)}
                </h4>
                <ul className="space-y-1">
                  {group.edges.map((edge, index) => (
                    <li
                      key={`${side}:${group.module}:${edge.fromName}:${edge.toName}:${edge.file}:${edge.line}:${index}`}
                      data-boundary-edge={side}
                      className="rounded border border-line bg-bg p-1.5"
                    >
                      <div className="flex items-start gap-1">
                        <ArrowRight
                          className="mt-0.5 h-2.5 w-2.5 shrink-0 text-warn"
                          aria-hidden="true"
                        />
                        <span className="min-w-0 flex-1 break-all font-mono text-[10px] text-ink">
                          {edge.fromName} {'\u2192'} {edge.toName}
                          <span className="block text-[9px] text-faint">
                            @ {edge.file || 'unknown'}:{edge.line}
                          </span>
                        </span>
                      </div>
                      <div className="mt-1 flex justify-end gap-1">
                        {edge.file ? (
                          <button
                            type="button"
                            aria-label={`Peek source for ${edge.fromName}`}
                            onClick={() => void openPeek(edge)}
                            className="inline-flex items-center gap-1 rounded border border-line px-1.5 py-0.5 text-[9.5px] text-muted transition-colors hover:text-ink focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50"
                          >
                            <Eye className="h-2.5 w-2.5" aria-hidden="true" />
                            Peek
                          </button>
                        ) : null}
                        {onFocus && externalId(edge) ? (
                          <button
                            type="button"
                            aria-label={`Focus ${externalId(edge)}`}
                            onClick={() => onFocus('function', externalId(edge) as string)}
                            className="inline-flex items-center gap-1 rounded border border-line px-1.5 py-0.5 text-[9.5px] text-muted transition-colors hover:text-ink focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50"
                          >
                            <Maximize2 className="h-2.5 w-2.5" aria-hidden="true" />
                            Focus
                          </button>
                        ) : null}
                      </div>
                    </li>
                  ))}
                </ul>
              </section>
            ))
          )}
        </div>
      ) : null}
    </div>
  );
}

/** Renders inbound and outbound pins for the active boundary. */
export default function BoundaryPins({ boundary, scope, onFocus }: BoundaryPinsProps) {
  const inbound = useMemo(() => boundary.inboundGroups, [boundary.inboundGroups]);
  const outbound = useMemo(() => boundary.outboundGroups, [boundary.outboundGroups]);
  return (
    <>
      <PinSide
        side="inbound"
        count={boundary.inbound.length}
        groups={inbound}
        scope={scope}
        onFocus={onFocus}
        align="left"
      />
      <PinSide
        side="outbound"
        count={boundary.outbound.length}
        groups={outbound}
        scope={scope}
        onFocus={onFocus}
        align="right"
      />
    </>
  );
}
