import React from 'react';
import { ArrowDown, ArrowUp, Plus, Trash2 } from 'lucide-react';
import Button from '../components/Button';
import IconButton from '../components/IconButton';
import type { DraftFnInput, DraftFnStep } from '../lib/types';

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
const ROW_CLASS =
  'h-8 min-w-0 flex-1 rounded border border-transparent bg-transparent px-1.5 font-mono text-[12px] text-ink placeholder:text-faint hover:border-line focus:border-line focus:bg-surface focus:outline-none focus:ring-1 focus:ring-accent/30';
const SMALL_CLASS =
  'mt-1 h-7 w-full rounded border border-line bg-bg px-1.5 font-mono text-[10.5px] text-ink placeholder:text-faint focus:border-accent/60 focus:outline-none focus:ring-1 focus:ring-accent/30';

interface DraftInputsProps {
  inputs: DraftFnInput[];
  typeListId: string;
  onChange: (index: number, patch: Partial<DraftFnInput>) => void;
  onMove: (index: number, delta: number) => void;
  onRemove: (index: number) => void;
  onAdd: () => void;
}

/** Ordered input rows: name, type, required, default, move and remove. */
export function DraftInputs({
  inputs,
  typeListId,
  onChange,
  onMove,
  onRemove,
  onAdd,
}: DraftInputsProps) {
  return (
    <div>
      <div className="mb-2 flex items-center justify-between">
        <span className="font-mono text-[9.5px] uppercase tracking-[0.14em] text-faint">
          Inputs ({inputs.length})
        </span>
        <Button size="sm" variant="ghost" onClick={onAdd}>
          <Plus className="h-3 w-3" aria-hidden="true" />
          Add input
        </Button>
      </div>
      <div className="space-y-2">
        {inputs.map((input, index) => (
          <div key={`${input.id || 'new'}:${index}`} className="border border-line bg-bg p-2">
            <div className="flex items-center gap-1">
              <input
                aria-label="Input name"
                className={ROW_CLASS}
                value={input.name}
                onChange={(event) => onChange(index, { name: event.target.value })}
                placeholder="amount"
              />
              <input
                aria-label="Input type"
                className="h-8 w-28 shrink-0 rounded border border-line bg-bg px-1.5 font-mono text-[11px] text-ink placeholder:text-faint focus:border-accent/60 focus:outline-none focus:ring-1 focus:ring-accent/30"
                list={typeListId}
                value={input.fieldType}
                onChange={(event) => onChange(index, { fieldType: event.target.value })}
                placeholder="string"
              />
              <button
                type="button"
                aria-pressed={input.required}
                title="Toggle required"
                className={`h-7 shrink-0 border px-2 font-mono text-[10px] transition-colors ${
                  input.required
                    ? 'border-accent/50 bg-accent/10 text-accent'
                    : 'border-line text-muted hover:border-line-strong hover:text-ink'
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
              <IconButton label="Remove input" size="sm" onClick={() => onRemove(index)}>
                <Trash2 className="h-3 w-3" aria-hidden="true" />
              </IconButton>
            </div>
            <input
              aria-label="Input default"
              className={SMALL_CLASS}
              value={input.default || ''}
              onChange={(event) => onChange(index, { default: event.target.value || undefined })}
              placeholder="default (optional)"
            />
          </div>
        ))}
      </div>
      <datalist id={typeListId}>
        {FIELD_TYPES.map((type) => (
          <option key={type} value={type} />
        ))}
      </datalist>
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
        <span className="font-mono text-[9.5px] uppercase tracking-[0.14em] text-faint">
          Steps ({steps.length})
        </span>
        <Button size="sm" variant="ghost" onClick={onAdd}>
          <Plus className="h-3 w-3" aria-hidden="true" />
          Add step
        </Button>
      </div>
      <div className="space-y-2">
        {steps.map((step, index) => (
          <div key={`${step.id || 'new'}:${index}`} className="border border-line bg-bg p-2">
            <div className="flex items-center gap-1">
              <span className="w-4 shrink-0 text-right font-mono text-[10px] text-faint">
                {index + 1}
              </span>
              <input
                aria-label="Step title"
                className={ROW_CLASS}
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
              <IconButton label="Remove step" size="sm" onClick={() => onRemove(index)}>
                <Trash2 className="h-3 w-3" aria-hidden="true" />
              </IconButton>
            </div>
            <input
              aria-label="Step detail"
              className={SMALL_CLASS}
              value={step.detail || ''}
              onChange={(event) => onChange(index, { detail: event.target.value || undefined })}
              placeholder="detail (optional)"
            />
          </div>
        ))}
      </div>
    </div>
  );
}
