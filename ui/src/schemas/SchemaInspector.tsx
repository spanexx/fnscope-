import React, { useId, useMemo, useState } from 'react';
import { AlertCircle, ArrowDown, ArrowUp, Plus, Trash2, X } from 'lucide-react';
import Button from '../components/Button';
import IconButton from '../components/IconButton';
import { ApiError, createSchema, deleteSchema, updateSchema } from '../api';
import {
  buildSchemaPayload,
  draftFromSchema,
  emptySchemaDraft,
  formatSchemaReferrers,
  parseConstraintValue,
  withConstraint,
} from '../lib/schema';
import type { SchemaField, SchemaRecord, SchemaRelation, ScopeDescriptor } from '../lib/types';

interface SchemaInspectorProps {
  scope: ScopeDescriptor;
  mode: 'create' | 'edit';
  schema: SchemaRecord | null;
  schemas: SchemaRecord[];
  onClose: () => void;
  onSaved: (schema: SchemaRecord) => void;
  onDeleted: (schemaId: string) => void;
}

const FIELD_TYPES = ['string', 'integer', 'number', 'boolean', 'datetime', 'uuid', 'money', 'json', 'text'];
const RELATION_KINDS = ['hasOne', 'hasMany', 'belongsTo', 'manyToMany'];
const PRESET_CONSTRAINTS = new Set(['unique', 'min', 'max', 'default']);
const INPUT_CLASS =
  'h-8 w-full rounded-md border border-line bg-bg px-2 font-mono text-[12px] text-ink placeholder:text-faint focus-visible:border-accent/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/30';

function errorMessage(error: unknown): string {
  if (error instanceof Error) return error.message;
  return String(error);
}

function asText(value: unknown): string {
  if (value === undefined || value === null) return '';
  if (typeof value === 'string') return value;
  if (typeof value === 'number' || typeof value === 'boolean') return String(value);
  return JSON.stringify(value);
}

/** Drawer body for creating or editing one schema; all ids stay server-owned. */
export default function SchemaInspector({
  scope,
  mode,
  schema,
  schemas,
  onClose,
  onSaved,
  onDeleted,
}: SchemaInspectorProps) {
  const typeListId = useId();
  const [draft, setDraft] = useState<SchemaRecord>(() =>
    schema ? draftFromSchema(schema) : emptySchemaDraft()
  );
  const [saving, setSaving] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [confirmingDelete, setConfirmingDelete] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [referrers, setReferrers] = useState<string[]>([]);
  const [customDrafts, setCustomDrafts] = useState<Record<number, { key: string; value: string }>>({});
  const [newRelation, setNewRelation] = useState({
    kind: 'belongsTo',
    targetSchemaId: schemas.find((entry) => entry.id !== draft.id)?.id ?? '',
    label: '',
  });

  const targets = useMemo(
    () => schemas.filter((entry) => entry.id && (entry.id !== draft.id || Boolean(draft.id))),
    [schemas, draft.id]
  );
  const isNew = mode === 'create';
  const title = isNew ? 'New schema' : draft.name || 'Schema';

  const updateField = (index: number, patch: Partial<SchemaField>) => {
    setDraft((current) => ({
      ...current,
      fields: current.fields.map((field, position) =>
        position === index ? { ...field, ...patch } : field
      ),
    }));
  };

  const moveField = (index: number, delta: number) => {
    setDraft((current) => {
      const next = [...current.fields];
      const target = index + delta;
      if (target < 0 || target >= next.length) return current;
      [next[index], next[target]] = [next[target], next[index]];
      return { ...current, fields: next };
    });
  };

  const removeField = (index: number) => {
    setDraft((current) => ({
      ...current,
      fields: current.fields.filter((_, position) => position !== index),
    }));
  };

  const addField = () => {
    setDraft((current) => ({
      ...current,
      fields: [
        ...current.fields,
        { id: '', name: '', fieldType: 'string', required: false, constraints: {} },
      ],
    }));
  };

  const setConstraint = (index: number, key: string, value: unknown) => {
    updateField(index, {
      constraints: withConstraint(draft.fields[index].constraints, key, value),
    });
  };

  const addCustomConstraint = (index: number) => {
    const entry = customDrafts[index];
    if (!entry || !entry.key.trim()) return;
    setConstraint(index, entry.key, parseConstraintValue(entry.value));
    setCustomDrafts((current) => ({ ...current, [index]: { key: '', value: '' } }));
  };

  const updateRelation = (index: number, patch: Partial<SchemaRelation>) => {
    setDraft((current) => ({
      ...current,
      relations: current.relations.map((relation, position) =>
        position === index ? { ...relation, ...patch } : relation
      ),
    }));
  };

  const removeRelation = (index: number) => {
    setDraft((current) => ({
      ...current,
      relations: current.relations.filter((_, position) => position !== index),
    }));
  };

  const addRelation = () => {
    if (!newRelation.targetSchemaId) return;
    setDraft((current) => ({
      ...current,
      relations: [
        ...current.relations,
        {
          id: '',
          kind: newRelation.kind.trim() || 'belongsTo',
          targetSchemaId: newRelation.targetSchemaId,
          ...(newRelation.label.trim() ? { label: newRelation.label.trim() } : {}),
        },
      ],
    }));
    setNewRelation((current) => ({ ...current, label: '' }));
  };

  const save = async () => {
    if (!draft.name.trim()) {
      setError('A schema name is required.');
      return;
    }
    for (const field of draft.fields) {
      if (!field.name.trim() || !field.fieldType.trim()) {
        setError('Every field needs a name and a type.');
        return;
      }
    }
    setSaving(true);
    setError(null);
    setReferrers([]);
    try {
      const payload = buildSchemaPayload(draft);
      const saved = isNew
        ? await createSchema(scope, payload)
        : await updateSchema(scope, draft.id, payload);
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
    setReferrers([]);
    try {
      await deleteSchema(scope, draft.id);
      onDeleted(draft.id);
    } catch (caught) {
      if (caught instanceof ApiError && caught.status === 409) {
        setError('Not deleted — schema is referenced');
        setReferrers(formatSchemaReferrers(caught.body));
      } else {
        setError(errorMessage(caught));
      }
    } finally {
      setDeleting(false);
      setConfirmingDelete(false);
    }
  };

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex shrink-0 items-center gap-2 border-b border-line px-4 py-3">
        <span className="border border-accent/40 bg-accent/10 px-1.5 py-0.5 font-mono text-[9px] uppercase tracking-[0.14em] text-accent">
          SCHEMA
        </span>
        <div className="min-w-0 flex-1">
          <div className="truncate text-[14px] font-semibold text-ink">{title}</div>
          <div className="font-mono text-[10px] text-faint">
            {isNew ? 'new record · server assigns ids' : draft.id}
          </div>
        </div>
        <IconButton label="Close schema inspector" onClick={onClose}>
          <X className="h-4 w-4" aria-hidden="true" />
        </IconButton>
      </div>

      <div className="min-h-0 flex-1 space-y-4 overflow-y-auto px-4 py-3">
        <label className="block">
          <span className="mb-1 block font-mono text-[9.5px] uppercase tracking-[0.14em] text-faint">
            Name
          </span>
          <input
            className={INPUT_CLASS}
            value={draft.name}
            onChange={(event) => setDraft((current) => ({ ...current, name: event.target.value }))}
            placeholder="User"
          />
        </label>

        <label className="block">
          <span className="mb-1 block font-mono text-[9.5px] uppercase tracking-[0.14em] text-faint">
            Description
          </span>
          <textarea
            className={`${INPUT_CLASS} h-16 resize-y py-1.5`}
            value={draft.description || ''}
            onChange={(event) =>
              setDraft((current) => ({ ...current, description: event.target.value }))
            }
            placeholder="Optional"
          />
        </label>

        <div>
          <div className="mb-2 flex items-center justify-between">
            <span className="font-mono text-[9.5px] uppercase tracking-[0.14em] text-faint">
              Fields
            </span>
            <Button size="sm" variant="ghost" onClick={addField}>
              <Plus className="h-3 w-3" aria-hidden="true" />
              Add field
            </Button>
          </div>
          <div className="space-y-2">
            {draft.fields.length ? (
              draft.fields.map((field, index) => (
                <div key={`${field.id || 'new'}:${index}`} className="border border-line bg-bg p-2">
                  <div className="flex items-center gap-1">
                    <input
                      aria-label="Field name"
                      className={INPUT_CLASS}
                      value={field.name}
                      onChange={(event) => updateField(index, { name: event.target.value })}
                      placeholder="email"
                    />
                    <input
                      aria-label="Field type"
                      className={INPUT_CLASS}
                      list={typeListId}
                      value={field.fieldType}
                      onChange={(event) => updateField(index, { fieldType: event.target.value })}
                      placeholder="string"
                    />
                    <label
                      className="flex shrink-0 items-center gap-1 font-mono text-[10px] text-muted"
                      title="Required"
                    >
                      <input
                        type="checkbox"
                        checked={field.required}
                        onChange={(event) => updateField(index, { required: event.target.checked })}
                      />
                      req
                    </label>
                    <IconButton
                      label="Move field up"
                      size="sm"
                      disabled={index === 0}
                      onClick={() => moveField(index, -1)}
                    >
                      <ArrowUp className="h-3 w-3" aria-hidden="true" />
                    </IconButton>
                    <IconButton
                      label="Move field down"
                      size="sm"
                      disabled={index === draft.fields.length - 1}
                      onClick={() => moveField(index, 1)}
                    >
                      <ArrowDown className="h-3 w-3" aria-hidden="true" />
                    </IconButton>
                    <IconButton label="Remove field" size="sm" onClick={() => removeField(index)}>
                      <Trash2 className="h-3 w-3" aria-hidden="true" />
                    </IconButton>
                  </div>

                  <div className="mt-1.5 flex flex-wrap items-center gap-2 font-mono text-[10px] text-faint">
                    <label className="flex items-center gap-1">
                      <input
                        type="checkbox"
                        checked={field.constraints.unique === true}
                        onChange={(event) =>
                          setConstraint(index, 'unique', event.target.checked ? true : undefined)
                        }
                      />
                      unique
                    </label>
                    {(['min', 'max', 'default'] as const).map((key) => (
                      <label key={key} className="flex items-center gap-1">
                        {key}
                        <input
                          className="h-6 w-20 rounded border border-line bg-bg px-1 font-mono text-[10px] text-ink"
                          value={asText(field.constraints[key])}
                          onChange={(event) =>
                            setConstraint(index, key, parseConstraintValue(event.target.value))
                          }
                        />
                      </label>
                    ))}
                  </div>

                  <div className="mt-1 flex flex-wrap items-center gap-1">
                    {Object.entries(field.constraints)
                      .filter(([key]) => !PRESET_CONSTRAINTS.has(key))
                      .map(([key, value]) => (
                        <span
                          key={key}
                          className="inline-flex items-center gap-1 border border-line px-1.5 py-0.5 font-mono text-[10px] text-muted"
                        >
                          {key}: {asText(value)}
                          <button
                            type="button"
                            aria-label={`Remove ${key} constraint`}
                            className="text-faint hover:text-err"
                            onClick={() => setConstraint(index, key, undefined)}
                          >
                            <X className="h-2.5 w-2.5" aria-hidden="true" />
                          </button>
                        </span>
                      ))}
                    <input
                      aria-label="Custom constraint key"
                      className="h-6 w-20 rounded border border-line bg-bg px-1 font-mono text-[10px]"
                      placeholder="key"
                      value={customDrafts[index]?.key ?? ''}
                      onChange={(event) =>
                        setCustomDrafts((current) => ({
                          ...current,
                          [index]: { key: event.target.value, value: current[index]?.value ?? '' },
                        }))
                      }
                    />
                    <input
                      aria-label="Custom constraint value"
                      className="h-6 w-24 rounded border border-line bg-bg px-1 font-mono text-[10px]"
                      placeholder="value"
                      value={customDrafts[index]?.value ?? ''}
                      onChange={(event) =>
                        setCustomDrafts((current) => ({
                          ...current,
                          [index]: { key: current[index]?.key ?? '', value: event.target.value },
                        }))
                      }
                    />
                    <button
                      type="button"
                      className="font-mono text-[10px] text-accent hover:underline"
                      onClick={() => addCustomConstraint(index)}
                    >
                      + add
                    </button>
                  </div>
                </div>
              ))
            ) : (
              <p className="font-mono text-[11px] text-faint">No fields yet.</p>
            )}
          </div>
          <datalist id={typeListId}>
            {FIELD_TYPES.map((type) => (
              <option key={type} value={type} />
            ))}
          </datalist>
        </div>

        <div>
          <span className="mb-2 block font-mono text-[9.5px] uppercase tracking-[0.14em] text-faint">
            Relations
          </span>
          <div className="space-y-2">
            {draft.relations.map((relation, index) => (
              <div key={`${relation.id || 'new'}:${index}`} className="flex items-center gap-1">
                <input
                  aria-label="Relation kind"
                  className={INPUT_CLASS}
                  list="fnscope-relation-kinds"
                  value={relation.kind}
                  onChange={(event) => updateRelation(index, { kind: event.target.value })}
                />
                <select
                  aria-label="Relation target"
                  className={INPUT_CLASS}
                  value={relation.targetSchemaId}
                  onChange={(event) =>
                    updateRelation(index, { targetSchemaId: event.target.value })
                  }
                >
                  {targets.map((target) => (
                    <option key={target.id} value={target.id}>
                      {target.name}
                    </option>
                  ))}
                </select>
                <input
                  aria-label="Relation label"
                  className={INPUT_CLASS}
                  value={relation.label || ''}
                  placeholder="label"
                  onChange={(event) =>
                    updateRelation(index, { label: event.target.value || undefined })
                  }
                />
                <IconButton
                  label="Remove relation"
                  size="sm"
                  onClick={() => removeRelation(index)}
                >
                  <Trash2 className="h-3 w-3" aria-hidden="true" />
                </IconButton>
              </div>
            ))}
          </div>
          {targets.length ? (
            <div className="mt-2 flex items-center gap-1">
              <input
                aria-label="New relation kind"
                className={INPUT_CLASS}
                list="fnscope-relation-kinds"
                value={newRelation.kind}
                onChange={(event) =>
                  setNewRelation((current) => ({ ...current, kind: event.target.value }))
                }
              />
              <select
                aria-label="New relation target"
                className={INPUT_CLASS}
                value={newRelation.targetSchemaId}
                onChange={(event) =>
                  setNewRelation((current) => ({ ...current, targetSchemaId: event.target.value }))
                }
              >
                {targets.map((target) => (
                  <option key={target.id} value={target.id}>
                    {target.name}
                  </option>
                ))}
              </select>
              <input
                aria-label="New relation label"
                className={INPUT_CLASS}
                value={newRelation.label}
                placeholder="label"
                onChange={(event) =>
                  setNewRelation((current) => ({ ...current, label: event.target.value }))
                }
              />
              <Button size="sm" variant="secondary" onClick={addRelation}>
                Add
              </Button>
            </div>
          ) : (
            <p className="mt-1 font-mono text-[10px] text-faint">
              Create another schema to add a relation.
            </p>
          )}
          <datalist id="fnscope-relation-kinds">
            {RELATION_KINDS.map((kind) => (
              <option key={kind} value={kind} />
            ))}
          </datalist>
        </div>

        {error ? (
          <div className="border border-err/40 bg-err/10 px-2.5 py-2 text-[12px] text-err">
            <div className="flex items-start gap-1.5">
              <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0" aria-hidden="true" />
              <div>
                <div className="font-medium">{error}</div>
                {referrers.length ? (
                  <ul className="mt-1 list-disc pl-4 font-mono text-[10.5px] text-muted">
                    {referrers.map((line) => (
                      <li key={line}>{line}</li>
                    ))}
                  </ul>
                ) : null}
              </div>
            </div>
          </div>
        ) : null}
      </div>

      <div className="flex shrink-0 items-center gap-2 border-t border-line px-4 py-2.5">
        <Button variant="primary" onClick={save} disabled={saving}>
          {saving ? 'Saving…' : 'Save schema'}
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
