import React from 'react';
import { createPortal } from 'react-dom';
import type { DraftFnRecord, EdgeTargetKind, SchemaRecord } from '../../types/index';

interface DraftHoverProps {
  draft: DraftFnRecord;
  left: number;
  top: number;
  schemas: SchemaRecord[];
  drafts?: DraftFnRecord[];
  onEnter: () => void;
  onLeave: () => void;
}

/** Scrollable, collision-aware draft preview: inputs, steps, returns, errors, edges. */
export default function DraftHover({
  draft,
  left,
  top,
  schemas,
  drafts = [],
  onEnter,
  onLeave,
}: DraftHoverProps) {
  return createPortal(
    <div
      role="tooltip"
      data-draft-hover
      aria-label={`${draft.name} draft details`}
      className="fixed z-50 max-h-[300px] w-[320px] overflow-y-auto overscroll-contain border border-accent/40 bg-panel p-2.5 shadow-2xl"
      style={{ left, top }}
      onMouseEnter={onEnter}
      onMouseLeave={onLeave}
    >
      <div className="flex flex-wrap items-center gap-1.5">
        <span className="border border-accent/40 bg-accent/10 px-1.5 py-0.5 font-mono text-[8.5px] uppercase tracking-[0.12em] text-accent">
          DRAFT FN
        </span>
        <span className="font-mono text-[9px] uppercase tracking-[0.1em] text-faint">
          {draft.kind}
        </span>
        <span className="font-mono text-[12px] font-semibold text-ink">{draft.name}</span>
      </div>
      {draft.module ? (
        <div className="mt-1 font-mono text-[9.5px] text-faint">module · {draft.module}</div>
      ) : null}
      {draft.description ? (
        <p className="mt-1 text-[11.5px] leading-4 text-muted">{draft.description}</p>
      ) : null}
      <div className="mt-2 font-mono text-[9px] uppercase tracking-[0.12em] text-faint">
        Inputs
      </div>
      <div className="mt-1 space-y-0.5">
        {draft.inputs.length ? (
          draft.inputs.map((input) => (
            <div
              key={input.id || input.name}
              className="flex items-baseline gap-1 font-mono text-[10.5px]"
            >
              <span className="truncate text-ink">{input.name}</span>
              <span className="shrink-0 text-faint">{input.fieldType}</span>
              {input.required ? (
                <span className="shrink-0 text-faint">· required</span>
              ) : null}
            </div>
          ))
        ) : (
          <div className="font-mono text-[10px] text-faint">none</div>
        )}
      </div>
      <div className="mt-2 font-mono text-[9px] uppercase tracking-[0.12em] text-faint">
        Steps
      </div>
      <div className="mt-1 space-y-0.5">
        {draft.steps.length ? (
          draft.steps.map((step, index) => (
            <div
              key={step.id || `${draft.id}:step:${index}`}
              className="font-mono text-[10.5px]"
            >
              <span className="text-faint">{index + 1}. </span>
              <span className="text-ink">{step.title}</span>
              {step.detail ? <span className="text-muted"> · {step.detail}</span> : null}
            </div>
          ))
        ) : (
          <div className="font-mono text-[10px] text-faint">none</div>
        )}
      </div>
      {draft.returns ? (
        <>
          <div className="mt-2 font-mono text-[9px] uppercase tracking-[0.12em] text-faint">
            Returns
          </div>
          <div className="mt-0.5 font-mono text-[10.5px] text-ink">{draft.returns}</div>
        </>
      ) : null}
      {draft.errors.length ? (
        <>
          <div className="mt-2 font-mono text-[9px] uppercase tracking-[0.12em] text-faint">
            Errors
          </div>
          <div className="mt-0.5 space-y-0.5 font-mono text-[10.5px] text-err">
            {draft.errors.map((line) => (
              <div key={line}>{line}</div>
            ))}
          </div>
        </>
      ) : null}
      <div className="mt-2 font-mono text-[9px] uppercase tracking-[0.12em] text-faint">
        Edges
      </div>
      <div className="mt-1 space-y-0.5">
        {draft.edges.length ? (
          draft.edges.map((edge) => {
            const targetId = String(
              edge.targetId ||
                (edge.targetKind === 'draft' ? edge.targetDraftId : edge.targetSchemaId) ||
                edge.targetSchemaId ||
                edge.targetDraftId ||
                ''
            ).trim();
            const targetKind: EdgeTargetKind =
              edge.targetKind === 'draft' ||
              (!edge.targetKind && Boolean(edge.targetDraftId) && !edge.targetSchemaId)
                ? 'draft'
                : 'schema';
            const targetName =
              targetKind === 'draft'
                ? drafts.find((entry) => entry.id === targetId)?.name || targetId
                : schemas.find((schema) => schema.id === targetId)?.name || targetId;
            return (
              <div
                key={edge.id || targetId}
                className="flex items-baseline gap-1 font-mono text-[10.5px]"
              >
                <span className="shrink-0 text-accent">{edge.kind}</span>
                <span className="truncate text-ink">{targetName}</span>
                {edge.label ? (
                  <span className="truncate text-faint">· {edge.label}</span>
                ) : null}
              </div>
            );
          })
        ) : (
          <div className="font-mono text-[10px] text-faint">none</div>
        )}
      </div>
    </div>,
    document.body
  );
}
