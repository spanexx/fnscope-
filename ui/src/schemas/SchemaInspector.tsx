import React, { useEffect, useId, useMemo, useState } from 'react';
import { createPortal } from 'react-dom';
import { AlertCircle, ArrowDown, ArrowUp, ChevronDown, GripVertical, Plus, Trash2, X } from 'lucide-react';
import Button from '../components/Button';
import IconButton from '../components/IconButton';
import JsonExplorer from '../components/JsonExplorer';
import { ApiError, createSchema, deleteSchema, updateSchema } from '../api';
import {
  buildSchemaPayload,
  constraintPillLabel,
  draftFromSchema,
  emptySchemaDraft,
  formatSchemaReferrers,
  parsePresetValue,
  withConstraint,
  type ConstraintPreset,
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
const PRESET_RULES: ConstraintPreset[] = ['unique', 'min', 'max', 'default', 'pattern', 'enum'];
const RULE_MENU_WIDTH = 246;

type RuleName = ConstraintPreset | 'custom';

/** One open rule menu or editor, anchored beside the field's + Rule button or pill. */
interface RulePanel {
  fieldIndex: number;
  x: number;
  y: number;
  stage: 'menu' | 'edit';
  rule: RuleName;
  key: string;
  text: string;
  value: unknown;
  originalKey?: string;
  error: string | null;
}

function presetForKey(key: string): RuleName {
  return (PRESET_RULES as string[]).includes(key) ? (key as ConstraintPreset) : 'custom';
}

const INPUT_CLASS =
  'h-8 w-full rounded-md border border-line bg-bg px-2 font-mono text-[12px] text-ink placeholder:text-faint focus-visible:border-accent/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/30';

function errorMessage(error: unknown): string {
  if (error instanceof Error) return error.message;
  return String(error);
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
  const [rulePanel, setRulePanel] = useState<RulePanel | null>(null);
  const [fieldDragIndex, setFieldDragIndex] = useState<number | null>(null);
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

  /** Moves a dragged field to the drop index without swapping unrelated rows. */
  const moveFieldTo = (from: number, to: number) => {
    setDraft((current) => {
      if (from === to || from < 0 || to < 0 || from >= current.fields.length) return current;
      const next = [...current.fields];
      const [field] = next.splice(from, 1);
      next.splice(Math.min(to, next.length), 0, field);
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

  const openRuleMenu = (index: number, event: React.MouseEvent<HTMLButtonElement>) => {
    const rect = event.currentTarget.getBoundingClientRect();
    setRulePanel({
      fieldIndex: index,
      x: rect.left,
      y: rect.bottom + 6,
      stage: 'menu',
      rule: 'unique',
      key: '',
      text: '',
      value: '',
      error: null,
    });
  };

  const openRuleEditor = (
    index: number,
    key: string,
    value: unknown,
    event: React.MouseEvent<HTMLElement>
  ) => {
    const rect = event.currentTarget.getBoundingClientRect();
    const rule = presetForKey(key);
    setRulePanel({
      fieldIndex: index,
      x: rect.left,
      y: rect.bottom + 6,
      stage: 'edit',
      rule,
      key,
      text: rule === 'enum' || rule === 'custom' ? '' : String(value ?? ''),
      value: rule === 'enum' || rule === 'custom' ? value ?? (rule === 'enum' ? [] : '') : '',
      originalKey: key,
      error: null,
    });
  };

  const chooseRule = (rule: RuleName) => {
    if (!rulePanel) return;
    if (rule === 'unique') {
      setConstraint(rulePanel.fieldIndex, 'unique', true);
      setRulePanel(null);
      return;
    }
    setRulePanel({
      ...rulePanel,
      stage: 'edit',
      rule,
      key: rule === 'custom' ? '' : rule,
      text: '',
      value: rule === 'enum' ? [] : '',
      originalKey: undefined,
      error: null,
    });
  };

  const saveRule = () => {
    if (!rulePanel) return;
    const key = rulePanel.rule === 'custom' ? rulePanel.key.trim() : rulePanel.rule;
    if (!key) {
      setRulePanel({ ...rulePanel, error: 'Rule key is required.' });
      return;
    }
    let value: unknown;
    if (rulePanel.rule === 'unique') {
      value = true;
    } else if (rulePanel.rule === 'enum' || rulePanel.rule === 'custom') {
      value = rulePanel.value;
    } else {
      try {
        value = parsePresetValue(rulePanel.rule, rulePanel.text);
      } catch (error) {
        setRulePanel({
          ...rulePanel,
          error: error instanceof Error ? error.message : String(error),
        });
        return;
      }
    }
    if (rulePanel.rule === 'enum' && (!Array.isArray(value) || value.length === 0)) {
      setRulePanel({ ...rulePanel, error: 'Enum needs at least one value.' });
      return;
    }
    if (rulePanel.rule !== 'unique' && (value === '' || value === undefined || value === null)) {
      setRulePanel({ ...rulePanel, error: 'Rule value is required.' });
      return;
    }
    if (rulePanel.originalKey && rulePanel.originalKey !== key) {
      setConstraint(rulePanel.fieldIndex, rulePanel.originalKey, undefined);
    }
    setConstraint(rulePanel.fieldIndex, key, value);
    setRulePanel(null);
  };

  useEffect(() => {
    if (!rulePanel) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') setRulePanel(null);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [rulePanel]);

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
              Fields ({draft.fields.length})
            </span>
            <Button size="sm" variant="ghost" onClick={addField}>
              <Plus className="h-3 w-3" aria-hidden="true" />
              Add field
            </Button>
          </div>
          <div className="space-y-2">
            {draft.fields.length ? (
              draft.fields.map((field, index) => (
                <div
                  key={`${field.id || 'new'}:${index}`}
                  className={`border bg-bg p-2 transition-colors ${
                    fieldDragIndex === index ? 'border-accent/60' : 'border-line'
                  }`}
                  onDragOver={(event) => event.preventDefault()}
                  onDrop={(event) => {
                    event.preventDefault();
                    if (fieldDragIndex !== null) moveFieldTo(fieldDragIndex, index);
                    setFieldDragIndex(null);
                  }}
                >
                  <div className="flex items-center gap-1">
                    <span
                      draggable
                      role="button"
                      tabIndex={-1}
                      aria-label={`Drag ${field.name || 'field'} to reorder`}
                      title="Drag to reorder"
                      className="grid h-7 w-5 shrink-0 cursor-grab place-items-center text-faint hover:text-ink"
                      onDragStart={(event) => {
                        event.dataTransfer.setData('text/plain', String(index));
                        event.dataTransfer.effectAllowed = 'move';
                        setFieldDragIndex(index);
                      }}
                      onDragEnd={() => setFieldDragIndex(null)}
                    >
                      <GripVertical className="h-3.5 w-3.5" aria-hidden="true" />
                    </span>
                    <input
                      aria-label="Field name"
                      className="h-8 min-w-0 flex-1 rounded border border-transparent bg-transparent px-1.5 font-mono text-[12px] text-ink placeholder:text-faint hover:border-line focus:border-line focus:bg-surface focus:outline-none focus:ring-1 focus:ring-accent/30"
                      value={field.name}
                      onChange={(event) => updateField(index, { name: event.target.value })}
                      placeholder="email"
                    />
                    <div className="relative w-28 shrink-0">
                      <input
                        aria-label="Field type"
                        className="h-8 w-full appearance-none rounded border border-line bg-bg pl-2 pr-6 font-mono text-[11px] text-ink placeholder:text-faint focus:border-accent/60 focus:outline-none focus:ring-1 focus:ring-accent/30"
                        list={typeListId}
                        value={field.fieldType}
                        onChange={(event) => updateField(index, { fieldType: event.target.value })}
                        placeholder="string"
                      />
                      <ChevronDown
                        className="pointer-events-none absolute right-1.5 top-1/2 h-3 w-3 -translate-y-1/2 text-faint"
                        aria-hidden="true"
                      />
                    </div>
                    <button
                      type="button"
                      aria-pressed={field.required}
                      title="Toggle required"
                      className={`h-7 shrink-0 border px-2 font-mono text-[10px] transition-colors ${
                        field.required
                          ? 'border-accent/50 bg-accent/10 text-accent'
                          : 'border-line text-muted hover:border-line-strong hover:text-ink'
                      }`}
                      onClick={() => updateField(index, { required: !field.required })}
                    >
                      ✓ req
                    </button>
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

                  <div className="mt-1.5 flex flex-wrap items-center gap-1">
                    {Object.entries(field.constraints).map(([key, value]) => (
                      <span
                        key={key}
                        className="inline-flex items-center gap-0.5 border border-line bg-bg px-1.5 py-0.5 font-mono text-[10px] text-muted"
                      >
                        <button
                          type="button"
                          className="max-w-[190px] truncate text-left hover:text-ink focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50"
                          title={`Edit ${key} rule`}
                          onClick={(event) => openRuleEditor(index, key, value, event)}
                        >
                          {constraintPillLabel(key, value)}
                        </button>
                        <button
                          type="button"
                          aria-label={`Remove ${key} rule`}
                          className="text-faint hover:text-err focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-err/50"
                          onClick={() => setConstraint(index, key, undefined)}
                        >
                          <X className="h-2.5 w-2.5" aria-hidden="true" />
                        </button>
                      </span>
                    ))}
                    <button
                      type="button"
                      aria-label={`Add rule to ${field.name || 'field'}`}
                      className="inline-flex h-6 items-center gap-0.5 border border-dashed border-line px-1.5 font-mono text-[10px] text-accent hover:border-accent/60 hover:bg-accent/10 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50"
                      onClick={(event) => openRuleMenu(index, event)}
                    >
                      <Plus className="h-2.5 w-2.5" aria-hidden="true" />
                      Rule
                      <ChevronDown className="h-2.5 w-2.5" aria-hidden="true" />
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

      {rulePanel
        ? createPortal(
            <>
              <button
                type="button"
                aria-label="Close rule editor"
                className="fixed inset-0 z-30 cursor-default bg-transparent"
                onClick={() => setRulePanel(null)}
              />
              <div
                role="dialog"
                aria-label={rulePanel.stage === 'menu' ? 'Add rule' : 'Edit rule'}
                className="fixed z-40 border border-line-strong bg-panel p-2.5 shadow-2xl"
                style={{
                  width: RULE_MENU_WIDTH,
                  left: Math.min(
                    window.innerWidth - RULE_MENU_WIDTH - 12,
                    Math.max(8, rulePanel.x)
                  ),
                  top: Math.min(window.innerHeight - 360, Math.max(8, rulePanel.y)),
                }}
              >
                {rulePanel.stage === 'menu' ? (
                  <>
                    <div className="mb-2 font-mono text-[9px] uppercase tracking-[0.14em] text-faint">
                      Add rule · {draft.fields[rulePanel.fieldIndex]?.name || 'field'}
                    </div>
                    <div className="grid grid-cols-2 gap-1">
                      {PRESET_RULES.map((preset) => (
                        <button
                          key={preset}
                          type="button"
                          className="h-7 border border-line bg-bg px-2 text-left font-mono text-[10.5px] text-muted hover:border-accent/50 hover:text-ink"
                          onClick={() => chooseRule(preset)}
                        >
                          {preset}
                        </button>
                      ))}
                      <button
                        type="button"
                        className="col-span-2 h-7 border border-line bg-bg px-2 text-left font-mono text-[10.5px] text-muted hover:border-accent/50 hover:text-ink"
                        onClick={() => chooseRule('custom')}
                      >
                        Custom key / value…
                      </button>
                    </div>
                  </>
                ) : (
                  <>
                    <div className="mb-2 flex items-center gap-2">
                      <span className="font-mono text-[9px] uppercase tracking-[0.14em] text-faint">
                        {rulePanel.originalKey ? 'Edit rule' : 'Add rule'} ·{' '}
                        {draft.fields[rulePanel.fieldIndex]?.name || 'field'}
                      </span>
                      <span className="ml-auto border border-line px-1 font-mono text-[9px] text-muted">
                        {rulePanel.rule}
                      </span>
                    </div>

                    {rulePanel.rule === 'custom' ? (
                      <label className="mb-2 block">
                        <span className="mb-0.5 block font-mono text-[9px] uppercase tracking-[0.12em] text-faint">
                          Rule key
                        </span>
                        <input
                          aria-label="Rule key"
                          className="h-7 w-full rounded border border-line bg-bg px-1.5 font-mono text-[11px]"
                          value={rulePanel.key}
                          placeholder="validate"
                          autoFocus
                          onChange={(event) =>
                            setRulePanel((current) =>
                              current
                                ? { ...current, key: event.target.value, error: null }
                                : current
                            )
                          }
                        />
                      </label>
                    ) : null}

                    {rulePanel.rule === 'unique' ? (
                      <p className="mb-2 font-mono text-[10.5px] text-muted">
                        Reject duplicate values for this field.
                      </p>
                    ) : rulePanel.rule === 'enum' || rulePanel.rule === 'custom' ? (
                      <div className="mb-2 border border-line bg-bg p-1">
                        <div className="mb-1 flex items-center justify-between font-mono text-[9px] uppercase tracking-[0.12em] text-faint">
                          <span>JSON value</span>
                          <span className="normal-case tracking-normal text-faint">
                            add / edit with the JSON explorer
                          </span>
                        </div>
                        <JsonExplorer
                          value={
                            rulePanel.value ??
                            (rulePanel.rule === 'enum' ? [] : '')
                          }
                          onChange={(value) =>
                            setRulePanel((current) =>
                              current ? { ...current, value, error: null } : current
                            )
                          }
                          rootLabel={rulePanel.key || 'value'}
                          maxHeight={150}
                        />
                      </div>
                    ) : (
                      <label className="mb-2 block">
                        <span className="mb-0.5 block font-mono text-[9px] uppercase tracking-[0.12em] text-faint">
                          Rule value
                        </span>
                        <input
                          aria-label="Rule value"
                          className="h-7 w-full rounded border border-line bg-bg px-1.5 font-mono text-[11px]"
                          value={rulePanel.text}
                          autoFocus
                          inputMode={
                            rulePanel.rule === 'min' || rulePanel.rule === 'max'
                              ? 'decimal'
                              : 'text'
                          }
                          placeholder={
                            rulePanel.rule === 'min' || rulePanel.rule === 'max'
                              ? '0'
                              : rulePanel.rule === 'pattern'
                                ? '^[a-z]+$'
                                : 'value'
                          }
                          onChange={(event) =>
                            setRulePanel((current) =>
                              current
                                ? { ...current, text: event.target.value, error: null }
                                : current
                            )
                          }
                        />
                      </label>
                    )}

                    {rulePanel.error ? (
                      <p className="mb-2 font-mono text-[10px] text-err">{rulePanel.error}</p>
                    ) : null}

                    <div className="flex items-center gap-1">
                      {!rulePanel.originalKey ? (
                        <button
                          type="button"
                          className="h-7 border border-line px-2 font-mono text-[10px] text-muted"
                          onClick={() =>
                            setRulePanel((current) =>
                              current ? { ...current, stage: 'menu', error: null } : current
                            )
                          }
                        >
                          Back
                        </button>
                      ) : null}
                      <span className="flex-1" />
                      <button
                        type="button"
                        className="h-7 border border-line px-2 font-mono text-[10px] text-muted"
                        onClick={() => setRulePanel(null)}
                      >
                        Cancel
                      </button>
                      <button
                        type="button"
                        className="h-7 border border-accent bg-accent px-2 font-mono text-[10px] text-accent-ink"
                        onClick={saveRule}
                      >
                        {rulePanel.originalKey ? 'Save' : 'Add'}
                      </button>
                    </div>
                  </>
                )}
              </div>
            </>,
            document.body
          )
        : null}
    </div>
  );
}
