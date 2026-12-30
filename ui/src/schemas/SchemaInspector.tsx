import React, { useEffect, useMemo, useState } from 'react';
import { createPortal } from 'react-dom';
import { AlertCircle, ArrowDown, ArrowUp, ChevronDown, GripVertical, Plus, Trash2, X } from 'lucide-react';
import { AnnotateTargetButton } from '../annotations/AnnotationsContext';
import Button from '../components/Button';
import IconButton from '../components/IconButton';
import JsonExplorer from '../components/JsonExplorer';
import { SelectField, TypeField } from '../components/SelectField';
import { ADD, CARD, INPUT, LABEL, PILL, TEXTAREA } from '../components/formStyles';
import { ApiError, createSchema, deleteSchema, updateSchema } from '../api';
import { PANEL_WINDOW } from '../state/panelRecovery'; import { useFloatingPanelFrame } from '../components/panelWindowChrome';
import { buildSchemaPayload, constraintPillLabel, draftFromSchema, emptySchemaDraft, formatSchemaReferrers, parsePresetValue, withConstraint, type ConstraintPreset } from './schema';
import type { SchemaField, SchemaRecord, SchemaRelation, ScopeDescriptor } from '../types/index';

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
  const floatingFrame = useFloatingPanelFrame();
  const hideWindowChrome = PANEL_WINDOW === 'inspector' || floatingFrame;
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
      <div className="flex shrink-0 items-center gap-2 border-b border-line px-5 py-3">
        <span className="rounded-md border border-accent/40 bg-accent/10 px-1.5 py-0.5 font-mono text-[9px] uppercase tracking-[0.14em] text-accent">
          SCHEMA
        </span>
        <div className="min-w-0 flex-1">
          <div className="truncate text-[14px] font-semibold text-ink">{title}</div>
          <div className="font-mono text-[10px] text-faint">
            {isNew ? 'new record · server assigns ids' : draft.id}
          </div>
        </div>
        {!isNew && draft.id ? (
          <AnnotateTargetButton
            targetKind="schema"
            targetId={draft.id}
            targetName={draft.name}
          />
        ) : null}
        {hideWindowChrome ? null : <IconButton label="Close schema inspector" onClick={onClose}>
          <X className="h-4 w-4" aria-hidden="true" />
        </IconButton>}
      </div>

      <div className="min-h-0 flex-1 space-y-5 overflow-y-auto px-5 py-4">
        <label className="block">
          <span className={LABEL}>Name</span>
          <input
            className={INPUT}
            value={draft.name}
            onChange={(event) => setDraft((current) => ({ ...current, name: event.target.value }))}
            placeholder="User"
          />
        </label>

        <label className="block">
          <span className={LABEL}>Description</span>
          <textarea
            className={`${TEXTAREA} h-16`}
            value={draft.description || ''}
            onChange={(event) =>
              setDraft((current) => ({ ...current, description: event.target.value }))
            }
            placeholder="Optional"
          />
        </label>

        <div>
          <div className="mb-2 flex items-center justify-between">
            <span className={LABEL}>Fields ({draft.fields.length})</span>
            <button type="button" className={ADD} onClick={addField}>
              <Plus className="h-3 w-3" aria-hidden="true" />
              Add field
            </button>
          </div>
          <div className="space-y-2">
            {draft.fields.length ? (
              draft.fields.map((field, index) => (
                <div
                  key={`${field.id || 'new'}:${index}`}
                  className={`${CARD} transition-shadow ${
                    fieldDragIndex === index ? 'ring-1 ring-accent/60' : ''
                  }`}
                  onDragOver={(event) => event.preventDefault()}
                  onDrop={(event) => {
                    event.preventDefault();
                    if (fieldDragIndex !== null) moveFieldTo(fieldDragIndex, index);
                    setFieldDragIndex(null);
                  }}
                >
                  <div className="flex items-center gap-1.5">
                    <span
                      draggable
                      role="button"
                      tabIndex={-1}
                      aria-label={`Drag ${field.name || 'field'} to reorder`}
                      title="Drag to reorder"
                      className="grid h-9 w-5 shrink-0 cursor-grab place-items-center text-faint hover:text-ink"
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
                      className={`${INPUT} min-w-0 flex-1`}
                      value={field.name}
                      onChange={(event) => updateField(index, { name: event.target.value })}
                      placeholder="email"
                    />
                    <TypeField
                      ariaLabel="Field type"
                      className="w-32 shrink-0"
                      value={field.fieldType}
                      options={FIELD_TYPES}
                      onChange={(next) => updateField(index, { fieldType: next })}
                    />
                    <button
                      type="button"
                      aria-pressed={field.required}
                      title="Toggle required"
                      className={`h-8 shrink-0 rounded-md border px-2.5 font-mono text-[10px] transition-colors ${
                        field.required
                          ? 'border-warn/50 bg-warn/10 text-warn'
                          : 'border-line bg-bg text-muted hover:border-line-strong hover:text-ink'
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
                    <IconButton
                      label="Remove field"
                      size="sm"
                      className="hover:text-err hover:border-err/30 hover:bg-err/10"
                      onClick={() => removeField(index)}
                    >
                      <Trash2 className="h-3 w-3" aria-hidden="true" />
                    </IconButton>
                  </div>

                  <div className="mt-2.5 flex flex-wrap items-center gap-1.5 pl-7">
                    {Object.entries(field.constraints).map(([key, value]) => (
                      <span key={key} className={PILL}>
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
                      className="inline-flex h-[26px] items-center gap-0.5 rounded-md border border-dashed border-accent/50 px-2 font-mono text-[10px] text-accent hover:border-accent hover:bg-accent/10 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/30"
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
        </div>

        <div>
          <span className={LABEL}>Relations</span>
          <div className="space-y-2">
            {draft.relations.map((relation, index) => (
              <div key={`${relation.id || 'new'}:${index}`} className="flex items-center gap-2">
                <SelectField
                  ariaLabel="Relation kind"
                  className="w-32 shrink-0"
                  value={relation.kind}
                  options={RELATION_KINDS}
                  onChange={(kind) => updateRelation(index, { kind })}
                />
                <div className="relative min-w-0 flex-1">
                  <select
                    aria-label="Relation target"
                    className={`${INPUT} cursor-pointer appearance-none pr-7`}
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
                  <ChevronDown
                    className="pointer-events-none absolute right-2 top-1/2 h-3 w-3 -translate-y-1/2 text-faint"
                    aria-hidden="true"
                  />
                </div>
                <input
                  aria-label="Relation label"
                  className={`${INPUT} min-w-0 flex-1`}
                  value={relation.label || ''}
                  placeholder="label"
                  onChange={(event) =>
                    updateRelation(index, { label: event.target.value || undefined })
                  }
                />
                <IconButton
                  label="Remove relation"
                  size="sm"
                  className="hover:text-err hover:border-err/30 hover:bg-err/10"
                  onClick={() => removeRelation(index)}
                >
                  <Trash2 className="h-3 w-3" aria-hidden="true" />
                </IconButton>
              </div>
            ))}
          </div>
          {targets.length ? (
            <div className="mt-2 flex items-center gap-2">
              <SelectField
                ariaLabel="New relation kind"
                className="w-32 shrink-0"
                value={newRelation.kind}
                options={RELATION_KINDS}
                onChange={(kind) => setNewRelation((current) => ({ ...current, kind }))}
              />
              <div className="relative min-w-0 flex-1">
                <select
                  aria-label="New relation target"
                  className={`${INPUT} cursor-pointer appearance-none pr-7`}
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
                <ChevronDown
                  className="pointer-events-none absolute right-2 top-1/2 h-3 w-3 -translate-y-1/2 text-faint"
                  aria-hidden="true"
                />
              </div>
              <input
                aria-label="New relation label"
                className={`${INPUT} min-w-0 flex-1`}
                value={newRelation.label}
                placeholder="label"
                onChange={(event) =>
                  setNewRelation((current) => ({ ...current, label: event.target.value }))
                }
              />
              <Button size="drawer" variant="secondary" onClick={addRelation}>
                Add
              </Button>
            </div>
          ) : (
            <p className="mt-1 font-mono text-[10px] text-faint">
              Create another schema to add a relation.
            </p>
          )}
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

      <div className="flex shrink-0 items-center gap-2 border-t border-line px-5 py-3.5">
        <Button size="drawer" variant="primary" onClick={save} disabled={saving}>
          {saving ? 'Saving…' : 'Save schema'}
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
