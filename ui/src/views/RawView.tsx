import React, { useEffect, useState } from 'react';
import JsonBlock from '../invoke/JsonBlock';
import { AnnotateTargetButton, type AnnotationTargetKind } from '../annotations/AnnotationsContext';
import { resolveSelection, selectionKey, selectionLabel } from '../state/selection';
import InspectSwitcher from './InspectSwitcher';
import RunStatus from './RunStatus';
import type { CanvasViewProps } from './props';

/**
 * Raw canvas: the exact JSON of the selected function, schema or draft, with a
 * toggle that swaps to the whole project without changing the selection.
 */
export default function RawView(props: CanvasViewProps) {
  const { graph, fn, selection, blueprint, schemas, drafts, run } = props;
  const resolved = resolveSelection({ fn, schemas, drafts }, selection);
  const key = selectionKey(selection);
  const [mode, setMode] = useState<'selected' | 'full'>(selection ? 'selected' : 'full');

  // A new target is what the user asked to inspect; show it rather than a stale full view.
  useEffect(() => {
    setMode(key ? 'selected' : 'full');
  }, [key]);

  const hasSelected = resolved.kind !== 'scope';
  const full = mode === 'full' || !hasSelected;
  const label = selectionLabel(selection, { fn, schemas, drafts });

  const payload = full
    ? {
        blueprint: blueprint ?? null,
        schemas,
        drafts,
        functions: graph.functions,
      }
    : resolved.fn ?? resolved.schema ?? resolved.draft ?? null;
  const targetId = full ? 'project' : selection?.id ?? 'project';
  const filename = full ? 'project.json' : `${resolved.kind}-${targetId}.json`;
  const annotateTarget: { kind: AnnotationTargetKind; id: string; name: string } | null =
    !full && resolved.kind === 'fn' && resolved.fn
      ? { kind: 'function', id: resolved.fn.id, name: resolved.fn.name }
      : !full && resolved.kind === 'schema' && resolved.schema
        ? { kind: 'schema', id: resolved.schema.id, name: resolved.schema.name }
        : !full && resolved.kind === 'draft' && resolved.draft
          ? { kind: 'draft', id: resolved.draft.id, name: resolved.draft.name }
          : null;

  return (
    <div className="ws-canvas-frame">
      <div className="flex flex-wrap items-end justify-between gap-2">
        <div>
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-[12px] font-semibold uppercase tracking-[0.14em] text-muted">
              Raw manifest record
            </span>
            <InspectSwitcher {...props} />
            {resolved.fn && !full ? <RunStatus run={run} fn={resolved.fn} /> : null}
          </div>
          <div className="mt-1 flex flex-wrap items-center gap-2 font-mono text-[18px] text-ink">
            {full ? 'Full project' : label}
          </div>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <div className="inline-flex overflow-hidden rounded-md border border-line" role="group" aria-label="Raw scope">
            <button
              type="button"
              aria-pressed={!full}
              disabled={!hasSelected}
              onClick={() => setMode('selected')}
              className={`px-2.5 py-1 text-[12px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                !full ? 'bg-active text-ink' : 'text-muted hover:bg-raised hover:text-ink'
              } disabled:cursor-not-allowed disabled:opacity-50`}
            >
              Selected
            </button>
            <button
              type="button"
              aria-pressed={full}
              onClick={() => setMode('full')}
              className={`border-l border-line px-2.5 py-1 text-[12px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                full ? 'bg-active text-ink' : 'text-muted hover:bg-raised hover:text-ink'
              }`}
            >
              Full Project
            </button>
          </div>
          <span className="font-mono text-[11.5px] text-muted">{targetId}</span>
          {annotateTarget ? (
            <AnnotateTargetButton
              targetKind={annotateTarget.kind}
              targetId={annotateTarget.id}
              targetName={annotateTarget.name}
              showLabel
            />
          ) : null}
        </div>
      </div>

      <div className="mt-3">
        <JsonBlock
          label={filename}
          text={JSON.stringify(payload, null, 2)}
          rootLabel={full ? 'project' : 'record'}
          maxPreviewHeight={560}
          hint={
            full
              ? 'Intended blueprint, schemas, drafts and scanned functions for this scope; Copy JSON puts this exact text on the clipboard.'
              : 'Complete record from the served manifest; Copy JSON puts this exact text on the clipboard.'
          }
        />
      </div>
    </div>
  );
}
