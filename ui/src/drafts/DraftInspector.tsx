import React, { useId, useState } from 'react';
import { AlertCircle, Trash2, X } from 'lucide-react';
import Button from '../components/Button';
import IconButton from '../components/IconButton';
import { ApiError, createDraft, deleteDraft, updateDraft } from '../api';
import {
  buildDraftPayload,
  emptyDraft,
  newDraftInput,
  newDraftStep,
} from '../lib/drafts';
import { DraftInputs, DraftSteps } from './DraftFields';
import type { DraftFnRecord, SchemaRecord, ScopeDescriptor } from '../lib/types';

interface DraftInspectorProps {
  scope: ScopeDescriptor;
  mode: 'create' | 'edit';
  draft: DraftFnRecord | null;
  schemas: SchemaRecord[];
  onClose: () => void;
  onSaved: (draft: DraftFnRecord) => void;
  onDeleted: (fnId: string) => void;
}

const KIND_OPTIONS = ['controller', 'service', 'function', 'handler'];
const INPUT_CLASS =
  'h-8 w-full rounded-md border border-line bg-bg px-2 font-mono text-[12px] text-ink placeholder:text-faint focus-visible:border-accent/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/30';

/** Deep copy so inspector edits never mutate the polled draft record. */
function cloneDraft(draft: DraftFnRecord): DraftFnRecord {
  return {
    ...draft,
    inputs: draft.inputs.map((input) => ({ ...input })),
    steps: draft.steps.map((step) => ({ ...step })),
    errors: [...draft.errors],
    edges: draft.edges.map((edge) => ({ ...edge })),
  };
}

/** Prefer the server's JSON `error` text over the generic HTTP status message. */
function errorMessage(error: unknown): string {
  if (error instanceof ApiError) {
    const body = error.body;
    if (body && typeof body === 'object' && 'error' in body) {
      return String((body as { error: unknown }).error);
    }
    return error.message;
  }
  if (error instanceof Error) return error.message;
  return String(error);
}

/** Drawer body for creating or editing one draft; ids stay server-owned. */
export default function DraftInspector({
  scope,
  mode,
  draft: source,
  schemas,
  onClose,
  onSaved,
  onDeleted,
}: DraftInspectorProps) {
  const kindListId = useId();
  const typeListId = useId();
  const [draft, setDraft] = useState<DraftFnRecord>(() =>
    source ? cloneDraft(source) : emptyDraft()
  );
  const [saving, setSaving] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [confirmingDelete, setConfirmingDelete] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const isNew = mode === 'create';
  const title = isNew ? 'New draft' : draft.name || 'Draft function';

  const updateInput = (index: number, patch: Partial<DraftFnRecord['inputs'][number]>) =>
    setDraft((current) => ({
      ...current,
      inputs: current.inputs.map((input, position) =>
        position === index ? { ...input, ...patch } : input
      ),
    }));

  const moveInput = (index: number, delta: number) =>
    setDraft((current) => {
      const next = [...current.inputs];
      const target = index + delta;
      if (target < 0 || target >= next.length) return current;
      [next[index], next[target]] = [next[target], next[index]];
      return { ...current, inputs: next };
    });

  const removeInput = (index: number) =>
    setDraft((current) => ({
      ...current,
      inputs: current.inputs.filter((_, position) => position !== index),
    }));

  const updateStep = (index: number, patch: Partial<DraftFnRecord['steps'][number]>) =>
    setDraft((current) => ({
      ...current,
      steps: current.steps.map((step, position) =>
        position === index ? { ...step, ...patch } : step
      ),
    }));

  const moveStep = (index: number, delta: number) =>
    setDraft((current) => {
      const next = [...current.steps];
      const target = index + delta;
      if (target < 0 || target >= next.length) return current;
      [next[index], next[target]] = [next[target], next[index]];
      return { ...current, steps: next };
    });

  const removeStep = (index: number) =>
    setDraft((current) => ({
      ...current,
      steps: current.steps.filter((_, position) => position !== index),
    }));

  const removeEdge = (index: number) =>
    setDraft((current) => ({
      ...current,
      edges: current.edges.filter((_, position) => position !== index),
    }));

  const save = async () => {
    if (!draft.name.trim()) {
      setError('A draft name is required.');
      return;
    }
    if (!draft.kind.trim()) {
      setError('A draft kind is required.');
      return;
    }
    for (const input of draft.inputs) {
      if (!input.name.trim() || !input.fieldType.trim()) {
        setError('Every input needs a name and a type.');
        return;
      }
    }
    for (const step of draft.steps) {
      if (!step.title.trim()) {
        setError('Every step needs a title.');
        return;
      }
    }
    setSaving(true);
    setError(null);
    try {
      const payload = buildDraftPayload(draft);
      const saved = isNew
        ? await createDraft(scope, payload)
        : await updateDraft(scope, draft.id, payload);
      onSaved(saved);
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setSaving(false);
    }
  };

  const remove = async () => {
    if (!confirmingDelete) {
      setConfirmingDelete(true);
      return;
    }
    setDeleting(true);
    setError(null);
    try {
      await deleteDraft(scope, draft.id);
      onDeleted(draft.id);
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setDeleting(false);
      setConfirmingDelete(false);
    }
  };

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex shrink-0 items-center gap-2 border-b border-line px-4 py-3">
        <span className="border border-accent/40 bg-accent/10 px-1.5 py-0.5 font-mono text-[9px] uppercase tracking-[0.14em] text-accent">
          DRAFT FN
        </span>
        <div className="min-w-0 flex-1">
          <div className="truncate text-[14px] font-semibold text-ink">{title}</div>
          <div className="font-mono text-[10px] text-faint">
            {isNew ? 'new record · server assigns ids' : draft.id}
          </div>
        </div>
        <IconButton label="Close draft inspector" onClick={onClose}>
          <X className="h-4 w-4" aria-hidden="true" />
        </IconButton>
      </div>

      <div className="min-h-0 flex-1 space-y-4 overflow-y-auto px-4 py-3">
        <div className="grid grid-cols-[1fr_128px] gap-2">
          <label className="block">
            <span className="mb-1 block font-mono text-[9.5px] uppercase tracking-[0.14em] text-faint">
              Name
            </span>
            <input
              className={INPUT_CLASS}
              value={draft.name}
              onChange={(event) =>
                setDraft((current) => ({ ...current, name: event.target.value }))
              }
              placeholder="POST /checkout"
            />
          </label>
          <label className="block">
            <span className="mb-1 block font-mono text-[9.5px] uppercase tracking-[0.14em] text-faint">
              Kind
            </span>
            <input
              className={INPUT_CLASS}
              list={kindListId}
              value={draft.kind}
              onChange={(event) =>
                setDraft((current) => ({ ...current, kind: event.target.value }))
              }
              placeholder="controller"
            />
          </label>
        </div>
        <datalist id={kindListId}>
          {KIND_OPTIONS.map((option) => (
            <option key={option} value={option} />
          ))}
        </datalist>

        <label className="block">
          <span className="mb-1 block font-mono text-[9.5px] uppercase tracking-[0.14em] text-faint">
            Module
          </span>
          <input
            className={INPUT_CLASS}
            value={draft.module || ''}
            onChange={(event) =>
              setDraft((current) => ({ ...current, module: event.target.value || undefined }))
            }
            placeholder="checkout"
          />
        </label>

        <label className="block">
          <span className="mb-1 block font-mono text-[9.5px] uppercase tracking-[0.14em] text-faint">
            Description
          </span>
          <textarea
            className={`${INPUT_CLASS} h-14 resize-y py-1.5`}
            value={draft.description || ''}
            onChange={(event) =>
              setDraft((current) => ({
                ...current,
                description: event.target.value || undefined,
              }))
            }
            placeholder="Optional"
          />
        </label>

        <label className="block">
          <span className="mb-1 block font-mono text-[9.5px] uppercase tracking-[0.14em] text-faint">
            Returns
          </span>
          <input
            className={INPUT_CLASS}
            value={draft.returns || ''}
            onChange={(event) =>
              setDraft((current) => ({ ...current, returns: event.target.value || undefined }))
            }
            placeholder="Receipt"
          />
        </label>

        <DraftInputs
          inputs={draft.inputs}
          typeListId={typeListId}
          onChange={updateInput}
          onMove={moveInput}
          onRemove={removeInput}
          onAdd={() =>
            setDraft((current) => ({
              ...current,
              inputs: [...current.inputs, newDraftInput()],
            }))
          }
        />

        <DraftSteps
          steps={draft.steps}
          onChange={updateStep}
          onMove={moveStep}
          onRemove={removeStep}
          onAdd={() =>
            setDraft((current) => ({
              ...current,
              steps: [...current.steps, newDraftStep()],
            }))
          }
        />

        <div>
          <span className="mb-2 block font-mono text-[9.5px] uppercase tracking-[0.14em] text-faint">
            Edges ({draft.edges.length})
          </span>
          <div className="space-y-1">
            {draft.edges.length ? (
              draft.edges.map((edge, index) => (
                <div
                  key={`${edge.id || 'new'}:${index}`}
                  className="flex items-center gap-1 border border-line bg-bg px-1.5 py-1 font-mono text-[10.5px]"
                >
                  <span className="shrink-0 text-accent">{edge.kind}</span>
                  <span className="min-w-0 flex-1 truncate text-ink">
                    {schemas.find((schema) => schema.id === edge.targetSchemaId)?.name ||
                      edge.targetSchemaId}
                  </span>
                  {edge.label ? (
                    <span className="max-w-[40%] truncate text-faint">{edge.label}</span>
                  ) : null}
                  <IconButton label="Remove edge" size="sm" onClick={() => removeEdge(index)}>
                    <Trash2 className="h-3 w-3" aria-hidden="true" />
                  </IconButton>
                </div>
              ))
            ) : (
              <p className="font-mono text-[10.5px] text-faint">
                Wire edges from the canvas port.
              </p>
            )}
          </div>
        </div>

        <label className="block">
          <span className="mb-1 block font-mono text-[9.5px] uppercase tracking-[0.14em] text-faint">
            Errors (one branch per line)
          </span>
          <textarea
            className={`${INPUT_CLASS} h-16 resize-y py-1.5`}
            value={draft.errors.join('\n')}
            onChange={(event) =>
              setDraft((current) => ({ ...current, errors: event.target.value.split('\n') }))
            }
            placeholder={'card_declined\nout_of_stock'}
          />
        </label>

        {error ? (
          <div className="border border-err/40 bg-err/10 px-2.5 py-2 text-[12px] text-err">
            <div className="flex items-start gap-1.5">
              <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0" aria-hidden="true" />
              <div>{error}</div>
            </div>
          </div>
        ) : null}
      </div>

      <div className="flex shrink-0 items-center gap-2 border-t border-line px-4 py-2.5">
        <Button variant="primary" onClick={save} disabled={saving}>
          {saving ? 'Saving…' : 'Save draft'}
        </Button>
        {isNew ? null : (
          <Button
            variant={confirmingDelete ? 'primary' : 'secondary'}
            onClick={remove}
            disabled={deleting}
          >
            {deleting ? 'Deleting…' : confirmingDelete ? 'Confirm delete' : 'Delete'}
          </Button>
        )}
        <span className="flex-1" />
        <Button variant="ghost" onClick={onClose}>
          Cancel
        </Button>
      </div>
    </div>
  );
}
