import React, { useCallback, useEffect, useState } from 'react';
import { Boxes, Loader2, Pencil, Plus, Trash2 } from 'lucide-react';
import Button from '../components/Button';
import { INPUT, LABEL, TEXTAREA } from '../components/formStyles';
import { AnnotateTargetButton } from '../annotations/AnnotationsContext';
import { createType, deleteType, fetchSchemas, fetchTypes, updateType } from '../api';
import {
  matchingSchemaForType,
  normalizeTypeDefinition,
  parseTypeFields,
  typeFieldsText,
  typeSummary,
  type TypeDefinition,
} from '../lib/typeDefs';
import type { SchemaRecord, ScopeDescriptor } from '../lib/types';

interface TypesPanelProps {
  scope: ScopeDescriptor | null;
  onOpenSchema: (schemaId: string) => void;
}

const KINDS = ['model', 'type', 'interface', 'enum'];

/** Project-scoped Type/Model list and editor, inside the Goal workspace Types tab. */
export default function TypesPanel({ scope, onOpenSchema }: TypesPanelProps) {
  const [types, setTypes] = useState<TypeDefinition[]>([]);
  const [schemas, setSchemas] = useState<SchemaRecord[]>([]);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [expandedId, setExpandedId] = useState<string | null>(null);
  const [formOpen, setFormOpen] = useState(false);
  const [editing, setEditing] = useState<TypeDefinition | null>(null);
  const [name, setName] = useState('');
  const [kind, setKind] = useState('model');
  const [description, setDescription] = useState('');
  const [definition, setDefinition] = useState('');
  const [fieldsText, setFieldsText] = useState('');

  const load = useCallback(async () => {
    if (!scope || scope.compatibility) return;
    setLoading(true);
    setError(null);
    try {
      const [typeList, schemaList] = await Promise.all([fetchTypes(scope), fetchSchemas(scope)]);
      setTypes(typeList);
      setSchemas(schemaList);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setLoading(false);
    }
  }, [scope]);

  useEffect(() => {
    void load();
  }, [load]);

  const resetForm = () => {
    setEditing(null);
    setName('');
    setKind('model');
    setDescription('');
    setDefinition('');
    setFieldsText('');
    setError(null);
  };

  const openCreate = () => {
    resetForm();
    setFormOpen(true);
  };

  const openEdit = (item: TypeDefinition) => {
    setEditing(item);
    setName(item.name);
    setKind(item.kind || 'model');
    setDescription(item.description ?? '');
    setDefinition(item.definition ?? '');
    setFieldsText(typeFieldsText(item.fields));
    setError(null);
    setFormOpen(true);
  };

  const save = async () => {
    if (!scope || busy) return;
    const payload = {
      name: name.trim(),
      kind: kind.trim() || 'model',
      ...(description.trim() ? { description: description.trim() } : {}),
      fields: parseTypeFields(fieldsText),
      ...(definition.trim() ? { definition: definition.trim() } : {}),
    };
    if (!payload.name) {
      setError('Type name is required.');
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const saved = editing
        ? await updateType(scope, editing.id, payload)
        : await createType(scope, payload);
      setFormOpen(false);
      resetForm();
      await load();
      setExpandedId(saved.id);
      window.dispatchEvent(new CustomEvent('fnscope:context-library-changed'));
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(false);
    }
  };

  const remove = async (item: TypeDefinition) => {
    if (!scope || busy) return;
    setBusy(true);
    setError(null);
    try {
      await deleteType(scope, item.id);
      if (expandedId === item.id) setExpandedId(null);
      if (editing?.id === item.id) {
        setFormOpen(false);
        resetForm();
      }
      await load();
      window.dispatchEvent(new CustomEvent('fnscope:context-library-changed'));
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setBusy(false);
    }
  };

  const preview = normalizeTypeDefinition(
    formOpen
      ? { name, kind, description, definition, fields: parseTypeFields(fieldsText) }
      : null
  );

  return (
    <div role="tabpanel" id="fnscope-goal-panel-types" aria-labelledby="fnscope-goal-tab-types" className="space-y-4">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div>
          <h3 className="text-[15px] font-semibold text-ink">Types / Models</h3>
          <p className="mt-1 max-w-[660px] text-[12.5px] leading-5 text-muted">
            Project type definitions live separately from Blueprint schemas and cross-link by
            name. Mention them with <span className="font-mono text-ink">@</span> or attach one
            as bounded context; the assistant receives only the summary, never a whole file.
          </p>
        </div>
        <Button variant="primary" size="sm" disabled={loading || busy} onClick={openCreate}>
          <Plus className="h-3.5 w-3.5" aria-hidden="true" />
          Add type
        </Button>
      </div>

      {error ? (
        <div
          role="alert"
          className="flex items-start gap-2.5 rounded-lg border border-err/35 bg-err/10 px-3.5 py-2.5 text-[13px] leading-5 text-ink"
        >
          <Boxes className="mt-0.5 h-4 w-4 shrink-0 text-err" aria-hidden="true" />
          <span className="whitespace-pre-wrap">{error}</span>
        </div>
      ) : null}

      {formOpen ? (
        <section className="rounded-xl border border-line bg-bg p-5">
          <h4 className="text-[14px] font-semibold text-ink">
            {editing ? `Edit ${editing.name}` : 'New type / model'}
          </h4>
          <div className="mt-4 grid gap-4">
            <div className="grid gap-4 sm:grid-cols-[1fr_170px]">
              <div>
                <label htmlFor="fnscope-type-name" className={LABEL}>
                  Name
                </label>
                <input
                  id="fnscope-type-name"
                  type="text"
                  value={name}
                  onChange={(event) => setName(event.target.value)}
                  placeholder="Wallet"
                  className={`${INPUT} h-10 text-[13.5px]`}
                />
              </div>
              <div>
                <label htmlFor="fnscope-type-kind" className={LABEL}>
                  Kind
                </label>
                <select
                  id="fnscope-type-kind"
                  value={kind}
                  onChange={(event) => setKind(event.target.value)}
                  className={`${INPUT} h-10 text-[13.5px]`}
                >
                  {KINDS.map((option) => (
                    <option key={option} value={option}>
                      {option}
                    </option>
                  ))}
                </select>
              </div>
            </div>
            <div>
              <label htmlFor="fnscope-type-description" className={LABEL}>
                Description
              </label>
              <input
                id="fnscope-type-description"
                type="text"
                value={description}
                onChange={(event) => setDescription(event.target.value)}
                placeholder="Domain model for guest credit"
                className={`${INPUT} h-10 text-[13.5px]`}
              />
            </div>
            <div>
              <label htmlFor="fnscope-type-fields" className={LABEL}>
                Fields (one per line: <span className="font-mono">name: type</span>; add `?` for optional)
              </label>
              <textarea
                id="fnscope-type-fields"
                rows={4}
                value={fieldsText}
                onChange={(event) => setFieldsText(event.target.value)}
                placeholder={'id: string\nbalance: money\nstatus?: WalletStatus'}
                className={`${TEXTAREA} font-mono text-[12.5px] leading-5`}
              />
            </div>
            <div>
              <label htmlFor="fnscope-type-definition" className={LABEL}>
                Raw definition (optional)
              </label>
              <textarea
                id="fnscope-type-definition"
                rows={3}
                value={definition}
                onChange={(event) => setDefinition(event.target.value)}
                placeholder="type Wallet = { id: string; balance: money }"
                className={`${TEXTAREA} font-mono text-[12.5px] leading-5`}
              />
            </div>
            {preview && preview.name ? (
              <p className="rounded-lg border border-line/70 bg-surface px-3 py-2 text-[12px] text-muted">
                Saves as{' '}
                <span className="font-medium text-ink">
                  {preview.kind} {preview.name}
                </span>{' '}
                with {preview.fields.length} field{preview.fields.length === 1 ? '' : 's'}.
              </p>
            ) : null}
            <div className="flex flex-wrap items-center gap-2 border-t border-line/70 pt-4">
              <Button variant="primary" size="md" disabled={busy} onClick={() => void save()}>
                {editing ? 'Save type' : 'Add type'}
              </Button>
              <Button
                size="md"
                disabled={busy}
                onClick={() => {
                  setFormOpen(false);
                  resetForm();
                }}
              >
                Cancel
              </Button>
              {busy ? (
                <span className="flex items-center gap-1.5 text-[12px] text-muted">
                  <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
                  Saving
                </span>
              ) : null}
            </div>
          </div>
        </section>
      ) : null}

      {loading && types.length === 0 ? (
        <p className="flex items-center gap-2 text-[12.5px] text-muted">
          <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
          Loading types
        </p>
      ) : types.length === 0 ? (
        <p className="rounded-xl border border-dashed border-line px-4 py-6 text-center text-[12.5px] text-muted">
          No types or models yet. Add one to mention it in the assistant as a bounded context target.
        </p>
      ) : (
        <div className="space-y-2.5">
          {types.map((item) => {
            const linked = matchingSchemaForType(item, schemas);
            const open = expandedId === item.id;
            return (
              <section key={item.id} className="overflow-hidden rounded-xl border border-line bg-bg">
                <div className="flex items-start gap-1 pr-2">
                <button
                  type="button"
                  aria-expanded={open}
                  onClick={() => setExpandedId(open ? null : item.id)}
                  className="flex min-w-0 flex-1 items-start justify-between gap-3 px-4 py-3 text-left transition-colors hover:bg-raised/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-accent/50"
                >
                  <span className="min-w-0">
                    <span className="flex flex-wrap items-center gap-2">
                      <span className="font-medium text-ink">{item.name}</span>
                      <span className="rounded border border-line bg-surface px-1.5 py-0.5 font-mono text-[10px] uppercase tracking-[0.04em] text-muted">
                        {item.kind}
                      </span>
                      {linked ? (
                        <span className="rounded border border-accent/30 bg-accent/10 px-1.5 py-0.5 text-[10px] text-accent">
                          links Schema {linked.name}
                        </span>
                      ) : null}
                    </span>
                    <span className="mt-1 block truncate text-[12px] text-muted">
                      {typeSummary(item)}
                    </span>
                  </span>
                  <span className="shrink-0 font-mono text-[10px] text-faint">{item.id}</span>
                </button>
                <AnnotateTargetButton
                  targetKind="type"
                  targetId={item.id}
                  targetName={item.name}
                  className="mt-2.5 shrink-0"
                />
                </div>
                {open ? (
                  <div className="border-t border-line/70 px-4 py-3">
                    {item.description ? (
                      <p className="text-[13px] leading-5 text-muted">{item.description}</p>
                    ) : null}
                    {item.fields.length ? (
                      <table className="mt-3 w-full text-left text-[12px]">
                        <thead>
                          <tr className="text-faint">
                            <th className="py-1 font-medium">Field</th>
                            <th className="py-1 font-medium">Type</th>
                            <th className="py-1 font-medium">Required</th>
                          </tr>
                        </thead>
                        <tbody>
                          {item.fields.map((field) => (
                            <tr key={field.id || field.name} className="border-t border-line/50">
                              <td className="py-1.5 font-mono text-ink">{field.name}</td>
                              <td className="py-1.5 font-mono text-muted">{field.fieldType}</td>
                              <td className="py-1.5 text-muted">{field.required ? 'yes' : 'no'}</td>
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    ) : null}
                    {item.definition ? (
                      <pre className="mt-3 overflow-x-auto rounded-lg border border-line/70 bg-surface p-3 font-mono text-[11.5px] leading-5 text-ink">
                        {item.definition}
                      </pre>
                    ) : null}
                    <div className="mt-3 flex flex-wrap items-center gap-2">
                      <Button size="sm" disabled={busy} onClick={() => openEdit(item)}>
                        <Pencil className="h-3.5 w-3.5" aria-hidden="true" />
                        Edit
                      </Button>
                      {linked ? (
                        <Button size="sm" onClick={() => onOpenSchema(linked.id)}>
                          Open Schema {linked.name}
                        </Button>
                      ) : null}
                      <Button size="sm" disabled={busy} onClick={() => void remove(item)}>
                        <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                        Delete
                      </Button>
                    </div>
                  </div>
                ) : null}
              </section>
            );
          })}
        </div>
      )}
    </div>
  );
}
