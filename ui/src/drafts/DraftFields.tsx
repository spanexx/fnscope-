import React from 'react';
import { ArrowDown, ArrowUp, Link2, Plus, Trash2 } from 'lucide-react';
import IconButton from '../components/IconButton';
import { TypeField } from '../components/SelectField';
import { ADD, CARD, INPUT, LABEL, SMALL_INPUT } from '../components/formStyles';
import type { DraftFnInput, DraftFnRecord, DraftFnStep, FnSchemaEdge, SchemaRecord } from '../types/index';

const FIELD_TYPES = [
  'string',
  'integer',
  'number',
  'boolean',
  'datetime',
  'uuid',
  'money',
  'json',
  'text',
];

const TRASH_TONE = 'hover:text-err hover:border-err/30 hover:bg-err/10';

interface DraftInputsProps {
  inputs: DraftFnInput[];
  onChange: (index: number, patch: Partial<DraftFnInput>) => void;
  onMove: (index: number, delta: number) => void;
  onRemove: (index: number) => void;
  onAdd: () => void;
}

/** Ordered input rows: name, type, required, default, move and remove. */
export function DraftInputs({
  inputs,
  onChange,
  onMove,
  onRemove,
  onAdd,
}: DraftInputsProps) {
  return (
    <div>
      <div className="mb-2 flex items-center justify-between">
        <span className={LABEL}>Inputs ({inputs.length})</span>
        <button type="button" className={ADD} onClick={onAdd}>
          <Plus className="h-3 w-3" aria-hidden="true" />
          Add input
        </button>
      </div>
      <div className="space-y-2">
        {inputs.length ? (
          inputs.map((input, index) => (
            <div key={`${input.id || 'new'}:${index}`} className={CARD}>
              <div className="flex items-center gap-1.5">
                <input
                  aria-label="Input name"
                  className={`${INPUT} min-w-0 flex-1`}
                  value={input.name}
                  onChange={(event) => onChange(index, { name: event.target.value })}
                  placeholder="amount"
                />
                <TypeField
                  ariaLabel="Input type"
                  className="w-28 shrink-0"
                  value={input.fieldType}
                  options={FIELD_TYPES}
                  onChange={(next) => onChange(index, { fieldType: next })}
                />
                <button
                  type="button"
                  aria-pressed={input.required}
                  title="Toggle required"
                  className={`h-8 shrink-0 rounded-md border px-2.5 font-mono text-[10px] transition-colors ${
                    input.required
                      ? 'border-warn/50 bg-warn/10 text-warn'
                      : 'border-line bg-bg text-muted hover:border-line-strong hover:text-ink'
                  }`}
                  onClick={() => onChange(index, { required: !input.required })}
                >
                  ✓ req
                </button>
                <IconButton
                  label="Move input up"
                  size="sm"
                  disabled={index === 0}
                  onClick={() => onMove(index, -1)}
                >
                  <ArrowUp className="h-3 w-3" aria-hidden="true" />
                </IconButton>
                <IconButton
                  label="Move input down"
                  size="sm"
                  disabled={index === inputs.length - 1}
                  onClick={() => onMove(index, 1)}
                >
                  <ArrowDown className="h-3 w-3" aria-hidden="true" />
                </IconButton>
                <IconButton
                  label="Remove input"
                  size="sm"
                  className={TRASH_TONE}
                  onClick={() => onRemove(index)}
                >
                  <Trash2 className="h-3 w-3" aria-hidden="true" />
                </IconButton>
              </div>
              <input
                aria-label="Input default"
                className={`${SMALL_INPUT} mt-2`}
                value={input.default || ''}
                onChange={(event) => onChange(index, { default: event.target.value || undefined })}
                placeholder="default (optional)"
              />
            </div>
          ))
        ) : (
          <p className="rounded-md border border-dashed border-line-strong px-3 py-3 font-mono text-[11px] text-faint">
            {'No inputs defined · Click + Add input'}
          </p>
        )}
      </div>
    </div>
  );
}

interface DraftStepsProps {
  steps: DraftFnStep[];
  onChange: (index: number, patch: Partial<DraftFnStep>) => void;
  onMove: (index: number, delta: number) => void;
  onRemove: (index: number) => void;
  onAdd: () => void;
}

/** Ordered step rows: title, detail, move and remove. */
export function DraftSteps({ steps, onChange, onMove, onRemove, onAdd }: DraftStepsProps) {
  return (
    <div>
      <div className="mb-2 flex items-center justify-between">
        <span className={LABEL}>Steps ({steps.length})</span>
        <button type="button" className={ADD} onClick={onAdd}>
          <Plus className="h-3 w-3" aria-hidden="true" />
          Add step
        </button>
      </div>
      <div className="space-y-2">
        {steps.length ? (
          steps.map((step, index) => (
            <div key={`${step.id || 'new'}:${index}`} className={CARD}>
              <div className="flex items-center gap-1.5">
                <span className="w-4 shrink-0 text-right font-mono text-[10px] text-faint">
                  {index + 1}
                </span>
                <input
                  aria-label="Step title"
                  className={`${INPUT} min-w-0 flex-1`}
                  value={step.title}
                  onChange={(event) => onChange(index, { title: event.target.value })}
                  placeholder="Validate request"
                />
                <IconButton
                  label="Move step up"
                  size="sm"
                  disabled={index === 0}
                  onClick={() => onMove(index, -1)}
                >
                  <ArrowUp className="h-3 w-3" aria-hidden="true" />
                </IconButton>
                <IconButton
                  label="Move step down"
                  size="sm"
                  disabled={index === steps.length - 1}
                  onClick={() => onMove(index, 1)}
                >
                  <ArrowDown className="h-3 w-3" aria-hidden="true" />
                </IconButton>
                <IconButton
                  label="Remove step"
                  size="sm"
                  className={TRASH_TONE}
                  onClick={() => onRemove(index)}
                >
                  <Trash2 className="h-3 w-3" aria-hidden="true" />
                </IconButton>
              </div>
              <input
                aria-label="Step detail"
                className={`${SMALL_INPUT} mt-2`}
                value={step.detail || ''}
                onChange={(event) => onChange(index, { detail: event.target.value || undefined })}
                placeholder="detail (optional)"
              />
            </div>
          ))
        ) : (
          <p className="rounded-md border border-dashed border-line-strong px-3 py-3 font-mono text-[11px] text-faint">
            {'No steps outlined · Click + Add step'}
          </p>
        )}
      </div>
    </div>
  );
}

interface DraftEdgesProps {
  edges: FnSchemaEdge[];
  schemas: SchemaRecord[];
  drafts?: DraftFnRecord[];
  onRemove: (index: number) => void;
}

/**
 * Read-only edge list. Edges are authored on the canvas (D-22: one payload),
 * so the drawer only shows what is already wired and can unlink a row.
 */
export function DraftEdges({ edges, schemas, drafts = [], onRemove }: DraftEdgesProps) {
  return (
    <div>
      <span className={LABEL}>Edges ({edges.length})</span>
      <div className="space-y-1.5">
        {edges.length ? (
          edges.map((edge, index) => {
            const targetId = String(
              edge.targetId ||
                (edge.targetKind === 'draft' ? edge.targetDraftId : edge.targetSchemaId) ||
                edge.targetSchemaId ||
                edge.targetDraftId ||
                ''
            ).trim();
            const targetKind =
              edge.targetKind === 'draft' ||
              (!edge.targetKind && Boolean(edge.targetDraftId) && !edge.targetSchemaId)
                ? 'draft'
                : 'schema';
            const targetName =
              targetKind === 'draft'
                ? drafts.find((draft) => draft.id === targetId)?.name || targetId
                : schemas.find((schema) => schema.id === targetId)?.name || targetId;
            return (
              <div
                key={`${edge.id || 'new'}:${index}`}
                className="flex items-center gap-2 rounded-md border border-line bg-surface px-3 py-2 font-mono text-[11px]"
              >
                <span className="shrink-0 rounded border border-accent/40 bg-accent/10 px-1.5 py-0.5 text-[9.5px] uppercase tracking-[0.08em] text-accent">
                  {edge.kind}
                </span>
                <span className="min-w-0 flex-1 truncate text-ink">{targetName}</span>
                {edge.label ? (
                  <span className="max-w-[40%] truncate text-faint">{edge.label}</span>
                ) : null}
                <IconButton
                  label="Remove edge"
                  size="sm"
                  className={TRASH_TONE}
                  onClick={() => onRemove(index)}
                >
                  <Trash2 className="h-3 w-3" aria-hidden="true" />
                </IconButton>
              </div>
            );
          })
        ) : (
          <div className="flex items-center gap-2 rounded-md border border-line bg-bg px-3 py-2.5 text-faint">
            <Link2 className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
            <span className="font-mono text-[11px]">Wire edges from the canvas port.</span>
          </div>
        )}
      </div>
    </div>
  );
}
