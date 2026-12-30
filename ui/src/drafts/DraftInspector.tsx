import React, { useState } from 'react';
import { AlertCircle, X } from 'lucide-react';
import { AnnotateTargetButton } from '../annotations/AnnotationsContext';
import Button from '../components/Button';
import IconButton from '../components/IconButton';
import { SelectField } from '../components/SelectField';
import { INPUT, LABEL, TEXTAREA } from '../components/formStyles';
import { ApiError, createDraft, deleteDraft, updateDraft } from '../api';
import { PANEL_WINDOW } from '../state/panelRecovery';
import { useFloatingPanelFrame } from '../components/panelWindowChrome';
import {
  buildDraftPayload,
  emptyDraft,
  newDraftInput,
  newDraftStep,
} from './index';
import { DraftEdges, DraftInputs, DraftSteps } from './DraftFields';
import type { DraftFnRecord, SchemaRecord, ScopeDescriptor } from '../types/index';

interface DraftInspectorProps {
  scope: ScopeDescriptor;
  mode: 'create' | 'edit';
  draft: DraftFnRecord | null;
  schemas: SchemaRecord[];
  drafts?: DraftFnRecord[];
  onClose: () => void;
  onSaved: (draft: DraftFnRecord) => void;
  onDeleted: (fnId: string) => void;
}

const KIND_OPTIONS = ['controller', 'service', 'function', 'handler'];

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
  drafts = [],
  onClose,
  onSaved,
  onDeleted,
}: DraftInspectorProps) {
  const floatingFrame = useFloatingPanelFrame();
  const hideWindowChrome = PANEL_WINDOW === 'inspector' || floatingFrame;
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
      <div className="flex shrink-0 items-center gap-2 border-b border-line px-5 py-3">
        <span className="rounded-md border border-accent/40 bg-accent/10 px-1.5 py-0.5 font-mono text-[9px] uppercase tracking-[0.14em] text-accent">
          DRAFT FN
        </span>
        <div className="min-w-0 flex-1">
          <div className="truncate text-[14px] font-semibold text-ink">{title}</div>
          <div className="font-mono text-[10px] text-faint">
            {isNew ? 'new record · server assigns ids' : draft.id}
          </div>
        </div>
        {!isNew && draft.id ? (
          <AnnotateTargetButton
            targetKind="draft"
            targetId={draft.id}
            targetName={draft.name}
          />
        ) : null}
        {hideWindowChrome ? null : <IconButton label="Close draft inspector" onClick={onClose}>
          <X className="h-4 w-4" aria-hidden="true" />
        </IconButton>}
      </div>

      <div className="min-h-0 flex-1 space-y-5 overflow-y-auto px-5 py-4">
        <div className="grid grid-cols-[1fr_150px] gap-2.5">
          <label className="block">
            <span className={LABEL}>Name</span>
            <input
              className={INPUT}
              value={draft.name}
              onChange={(event) =>
                setDraft((current) => ({ ...current, name: event.target.value }))
              }
              placeholder="POST /checkout"
            />
          </label>
          <label className="block">
            <span className={LABEL}>Kind</span>
            <SelectField
              ariaLabel="Kind"
              value={draft.kind}
              options={KIND_OPTIONS}
              onChange={(kind) => setDraft((current) => ({ ...current, kind }))}
            />
          </label>
        </div>

        <label className="block">
          <span className={LABEL}>Module</span>
          <input
            className={INPUT}
            value={draft.module || ''}
            onChange={(event) =>
              setDraft((current) => ({ ...current, module: event.target.value || undefined }))
            }
            placeholder="checkout"
          />
        </label>

        <label className="block">
          <span className={LABEL}>Description</span>
          <textarea
            className={`${TEXTAREA} h-14`}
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
          <span className={LABEL}>Returns</span>
          <input
            className={INPUT}
            value={draft.returns || ''}
            onChange={(event) =>
              setDraft((current) => ({ ...current, returns: event.target.value || undefined }))
            }
            placeholder="Receipt"
          />
        </label>

        <DraftInputs
          inputs={draft.inputs}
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

        <DraftEdges edges={draft.edges} schemas={schemas} drafts={drafts} onRemove={removeEdge} />

        <label className="block">
          <span className={LABEL}>Errors (one branch per line)</span>
          <textarea
            className={`${TEXTAREA} min-h-[76px] leading-relaxed`}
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

      <div className="flex shrink-0 items-center gap-2 border-t border-line px-5 py-3.5">
        <Button size="drawer" variant="primary" onClick={save} disabled={saving}>
          {saving ? 'Saving…' : 'Save draft'}
        </Button>
        {isNew ? null : (
          <Button size="drawer" variant="danger" onClick={remove} disabled={deleting}>
            {deleting ? 'Deleting…' : confirmingDelete ? 'Confirm delete' : 'Delete'}
          </Button>
        )}
        <span className="flex-1" />
        <Button size="drawer" variant="secondary" onClick={onClose}>
          Cancel
        </Button>
      </div>
    </div>
  );
}
