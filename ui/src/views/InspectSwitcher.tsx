import React from 'react';
import { AnnotateTargetButton, type AnnotationTargetKind } from '../annotations/AnnotationsContext';
import { parseSelectionKey, selectionKey } from '../state/selection';
import type { CanvasSelection } from '../state/selection';
import type { DraftFnRecord, FnGraph, SchemaRecord } from '../types/index';

interface InspectSwitcherProps {
  selection: CanvasSelection;
  graph: FnGraph;
  schemas: SchemaRecord[];
  drafts: DraftFnRecord[];
  onSelect: (fnId: string) => void;
  onSelectSchema: (schemaId: string, additive: boolean) => void;
  onSelectDraft: (draftId: string, additive: boolean) => void;
  onClearSelection: () => void;
}

/**
 * Compact native picker shared by the inspection views. A native select keeps
 * keyboard and screen-reader behaviour without a custom popover to trap focus.
 */
export default function InspectSwitcher({
  selection,
  graph,
  schemas,
  drafts,
  onSelect,
  onSelectSchema,
  onSelectDraft,
  onClearSelection,
}: InspectSwitcherProps) {
  const functions = graph.functions || [];
  const value = selectionKey(selection);
  const known = new Set<string>([
    ...functions.map((fn) => `fn:${fn.id}`),
    ...schemas.map((schema) => `schema:${schema.id}`),
    ...drafts.map((draft) => `draft:${draft.id}`),
  ]);
  const stray = value && !known.has(value) ? value : '';

  function choose(next: string) {
    const parsed = parseSelectionKey(next);
    if (!parsed) {
      onClearSelection();
      return;
    }
    if (parsed.kind === 'fn') onSelect(parsed.id);
    else if (parsed.kind === 'schema') onSelectSchema(parsed.id, false);
    else onSelectDraft(parsed.id, false);
  }

  let annotate: { kind: AnnotationTargetKind; id: string; name: string } | null = null;
  if (selection?.kind === 'fn') {
    const fn = functions.find((entry) => entry.id === selection.id);
    if (fn) annotate = { kind: 'function', id: fn.id, name: fn.name };
  } else if (selection?.kind === 'schema') {
    const schema = schemas.find((entry) => entry.id === selection.id);
    if (schema) annotate = { kind: 'schema', id: schema.id, name: schema.name };
  } else if (selection?.kind === 'draft') {
    const draft = drafts.find((entry) => entry.id === selection.id);
    if (draft) annotate = { kind: 'draft', id: draft.id, name: draft.name };
  }

  return (
    <span className="inline-flex min-w-0 items-center gap-1.5">
      <label className="inline-flex min-w-0 items-center gap-1.5">
      <span className="shrink-0 text-[10.5px] uppercase tracking-[0.12em] text-faint">
        Inspect
      </span>
      <select
        aria-label="Inspect item"
        value={value}
        onChange={(event) => choose(event.target.value)}
        className="max-w-[220px] truncate rounded-md border border-line bg-panel px-1.5 py-1 text-[12px] text-ink transition-colors hover:border-line-strong focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
      >
        <option value="">Scope overview</option>
        {stray ? <option value={stray}>{selection?.id}</option> : null}
        <optgroup label="Functions">
          {functions.map((fn) => (
            <option key={fn.id} value={`fn:${fn.id}`}>
              {fn.name}()
            </option>
          ))}
        </optgroup>
        <optgroup label="Schemas">
          {schemas.map((schema) => (
            <option key={schema.id} value={`schema:${schema.id}`}>
              {schema.name}
            </option>
          ))}
        </optgroup>
        <optgroup label="Drafts">
          {drafts.map((draft) => (
            <option key={draft.id} value={`draft:${draft.id}`}>
              {draft.name}
            </option>
          ))}
        </optgroup>
      </select>
      </label>
      {annotate ? (
        <AnnotateTargetButton
          targetKind={annotate.kind}
          targetId={annotate.id}
          targetName={annotate.name}
        />
      ) : null}
    </span>
  );
}
