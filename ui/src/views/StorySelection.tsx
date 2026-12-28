import React from 'react';
import { Boxes, FileCode, GitBranch, Layers, ListTree, Sparkles } from 'lucide-react';
import Badge from '../components/Badge';
import { AnnotateTargetButton } from '../annotations/AnnotationsContext';
import { entryPointCandidates } from '../graph/graph';
import { isEntryDraft } from '../drafts/draftStory';
import { schemaNeighbourhood } from '../state/selection';
import type { DraftNeighbour } from '../state/selection';
import type { FnRecord, SchemaRecord } from '../types/index';
import InspectSwitcher from './InspectSwitcher';
import { InlineEmpty } from './Panels';
import type { CanvasViewProps } from './props';

/** Story panes for a Schema Block and for scope mode. */

/** Edge verbs are freeform, so the lifecycle groups are matched case-insensitively. */
const CREATE_KINDS = new Set(['creates', 'create']);
const READ_KINDS = new Set(['reads', 'read']);
const MUTATE_KINDS = new Set(['mutates', 'mutate', 'deletes', 'delete', 'updates', 'update']);

function draftKind(entry: DraftNeighbour, kinds: Set<string>): boolean {
  return entry.kinds.some((kind) => kinds.has(kind.toLowerCase()));
}

function DraftRow({
  neighbour,
  onClick,
}: {
  neighbour: DraftNeighbour;
  onClick: () => void;
}) {
  return (
    <div className="flex items-center gap-1">
      <button
        type="button"
        onClick={onClick}
        className="flex min-w-0 flex-1 items-center justify-between gap-2 rounded-md border border-line bg-surface px-2 py-1.5 text-left transition-colors hover:border-accent/40 hover:bg-accent/[0.06] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
      >
        <span className="truncate font-mono text-[12.5px] text-ink">{neighbour.draft.name}</span>
        <span className="flex shrink-0 flex-wrap justify-end gap-1">
          {neighbour.kinds.length ? (
            neighbour.kinds.map((kind) => (
              <Badge key={kind} tone="info">
                {kind}
              </Badge>
            ))
          ) : (
            <Badge tone="neutral">draft</Badge>
          )}
        </span>
      </button>
      <AnnotateTargetButton
        targetKind="draft"
        targetId={neighbour.draft.id}
        targetName={neighbour.draft.name}
        className="shrink-0"
      />
    </div>
  );
}

/** Schema story: the declared shape, who writes it and how it connects. */
export function SchemaStory(props: CanvasViewProps & { schema: SchemaRecord }) {
  const { schema, schemas, drafts } = props;
  const neighbourhood = schemaNeighbourhood(schema, schemas, drafts);
  const created = neighbourhood.drafts.filter((entry) => draftKind(entry, CREATE_KINDS));
  const read = neighbourhood.drafts.filter((entry) => draftKind(entry, READ_KINDS));
  const mutated = neighbourhood.drafts.filter((entry) => draftKind(entry, MUTATE_KINDS));
  const classified = new Set(
    [...created, ...read, ...mutated].map((entry) => entry.draft.id)
  );
  const other = neighbourhood.drafts.filter((entry) => !classified.has(entry.draft.id));
  const sourceFile = (schema as SchemaRecord & { sourceFile?: string }).sourceFile;

  const lifecycle: Array<{ label: string; entries: DraftNeighbour[]; tone: string }> = [
    { label: 'Created by', entries: created, tone: 'text-ok' },
    { label: 'Read by', entries: read, tone: 'text-info' },
    { label: 'Mutated by', entries: mutated, tone: 'text-warn' },
  ];

  return (
    <div className="ws-canvas-frame">
      <div className="flex flex-wrap items-end justify-between gap-2">
        <div>
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-[12px] font-semibold uppercase tracking-[0.14em] text-muted">
              Story &middot; schema
            </span>
            <Badge tone="accent">schema</Badge>
            <InspectSwitcher {...props} />
            <AnnotateTargetButton
              targetKind="schema"
              targetId={schema.id}
              targetName={schema.name}
            />
          </div>
          <h1 className="mt-1 break-words font-mono text-[19px] leading-7 text-ink lg:text-[22px]">
            {schema.name}
          </h1>
          <div className="mt-1 flex flex-wrap items-center gap-2 text-[11.5px] text-muted">
            <span className="inline-flex items-center gap-1 font-mono">
              <ListTree className="h-3 w-3" aria-hidden="true" />
              {schema.fields.length} fields
            </span>
            <span className="inline-flex items-center gap-1 font-mono">
              <GitBranch className="h-3 w-3" aria-hidden="true" />
              {schema.relations.length} relations
            </span>
            <span className="inline-flex items-center gap-1 font-mono">
              <Boxes className="h-3 w-3" aria-hidden="true" />
              {neighbourhood.drafts.length} drafts
            </span>
            <span className="font-mono text-faint">{schema.id}</span>
          </div>
        </div>
        {schema.description ? (
          <p className="max-w-[420px] text-[12.5px] leading-4 text-muted">{schema.description}</p>
        ) : null}
      </div>

      <div className="mt-3 grid gap-3 lg:grid-cols-[minmax(0,1.3fr)_minmax(0,1fr)]">
        <div className="space-y-3">
          <section className="overflow-hidden rounded-xl border border-line bg-panel">
            <div className="flex items-center gap-2 border-b border-line px-3 py-2">
              <ListTree className="h-3.5 w-3.5 text-info" aria-hidden="true" />
              <span className="text-[13px] text-ink">Fields</span>
            </div>
            <div className="grid gap-1.5 p-3 sm:grid-cols-2">
              {schema.fields.length ? (
                schema.fields.map((field, index) => (
                  <div
                    key={field.id || `${field.name}-${index}`}
                    className="rounded-md bg-surface px-2.5 py-1.5"
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="truncate font-mono text-[12.5px] text-ink">{field.name}</span>
                      <Badge tone="info">{field.fieldType}</Badge>
                    </div>
                    <div className="mt-0.5 flex flex-wrap gap-1 text-[10.5px] text-muted">
                      <span>{field.required ? 'required' : 'optional'}</span>
                      {Object.entries(field.constraints || {}).map(([key, value]) => (
                        <span key={key} className="font-mono">
                          &middot; {key}: {typeof value === 'string' ? value : JSON.stringify(value)}
                        </span>
                      ))}
                    </div>
                  </div>
                ))
              ) : (
                <p className="text-[12px] text-faint">This schema declares no fields.</p>
              )}
            </div>
          </section>

          <section className="overflow-hidden rounded-xl border border-line bg-panel">
            <div className="flex items-center gap-2 border-b border-line px-3 py-2">
              <GitBranch className="h-3.5 w-3.5 text-accent" aria-hidden="true" />
              <span className="text-[13px] text-ink">Relations</span>
              <span className="ml-auto font-mono text-[11px] text-faint">
                {neighbourhood.inbound.length} in &middot; {neighbourhood.outbound.length} out
              </span>
            </div>
            <div className="space-y-1.5 p-3">
              {schema.relations.map((relation, index) => {
                const target = schemas.find((entry) => entry.id === relation.targetSchemaId);
                return (
                  <button
                    key={relation.id || `${relation.targetSchemaId}-${index}`}
                    type="button"
                    onClick={() => target && props.onSelectSchema(target.id, false)}
                    disabled={!target}
                    className="flex w-full items-center justify-between gap-2 rounded-md border border-line bg-surface px-2 py-1.5 text-left transition-colors hover:border-accent/40 hover:bg-accent/[0.06] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-default disabled:opacity-70"
                  >
                    <span className="truncate font-mono text-[12px] text-ink">
                      &rarr; {target?.name ?? relation.targetSchemaId}
                    </span>
                    <Badge tone="accent">{relation.kind || 'link'}</Badge>
                  </button>
                );
              })}
              {neighbourhood.inbound.map((referrer) => {
                const relation = referrer.relations.find(
                  (entry) => entry.targetSchemaId === schema.id
                );
                return (
                  <button
                    key={`in-${referrer.id}`}
                    type="button"
                    onClick={() => props.onSelectSchema(referrer.id, false)}
                    className="flex w-full items-center justify-between gap-2 rounded-md border border-dashed border-line-strong bg-surface px-2 py-1.5 text-left transition-colors hover:border-accent/40 hover:bg-accent/[0.06] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                  >
                    <span className="truncate font-mono text-[12px] text-muted">
                      &larr; {referrer.name}
                    </span>
                    <Badge tone="neutral">{relation?.kind || 'relation'}</Badge>
                  </button>
                );
              })}
              {!schema.relations.length && !neighbourhood.inbound.length ? (
                <InlineEmpty title="No relations" detail="No schema relation touches this block." />
              ) : null}
            </div>
          </section>
        </div>

        <aside className="space-y-3">
          <section className="rounded-xl border border-line bg-panel p-3">
            <div className="mb-2 flex items-center gap-2">
              <Sparkles className="h-3.5 w-3.5 text-accent" aria-hidden="true" />
              <span className="text-[13px] text-ink">Data lifecycle</span>
            </div>
            <div className="space-y-2">
              {lifecycle.map(({ label, entries, tone }) => (
                <div key={label}>
                  <div className={`mb-1 text-[11px] uppercase tracking-[0.12em] ${tone}`}>
                    {label} <span className="font-mono">{entries.length}</span>
                  </div>
                  <div className="space-y-1">
                    {entries.length ? (
                      entries.map((entry) => (
                        <DraftRow
                          key={`${label}-${entry.draft.id}`}
                          neighbour={entry}
                          onClick={() => props.onSelectDraft(entry.draft.id, false)}
                        />
                      ))
                    ) : (
                      <p className="px-1 text-[11.5px] text-faint">No draft records this edge.</p>
                    )}
                  </div>
                </div>
              ))}
              {other.length ? (
                <div>
                  <div className="mb-1 text-[11px] uppercase tracking-[0.12em] text-muted">
                    Other references <span className="font-mono">{other.length}</span>
                  </div>
                  <div className="space-y-1">
                    {other.map((entry) => (
                      <DraftRow
                        key={`other-${entry.draft.id}`}
                        neighbour={entry}
                        onClick={() => props.onSelectDraft(entry.draft.id, false)}
                      />
                    ))}
                  </div>
                </div>
              ) : null}
            </div>
          </section>

          {sourceFile ? (
            <section className="rounded-xl border border-dashed border-line-strong bg-panel p-3">
              <div className="flex items-center gap-2 text-[11px] uppercase tracking-[0.12em] text-muted">
                <FileCode className="h-3 w-3" aria-hidden="true" />
                Source file
              </div>
              <p className="mt-1 break-all font-mono text-[11.5px] text-muted">{sourceFile}</p>
            </section>
          ) : null}
        </aside>
      </div>
    </div>
  );
}

/** Scope story: the saved blueprint plus what this project currently contains. */
export function ScopeStory(props: CanvasViewProps) {
  const { graph, schemas, drafts, blueprint } = props;
  const entryPoints = entryPointCandidates(graph);
  const shown = entryPoints.slice(0, 16);
  const hidden = entryPoints.length - shown.length;

  const counts = [
    { label: 'Functions', value: graph.functions.length },
    { label: 'Schemas', value: schemas.length },
    { label: 'Drafts', value: drafts.length },
    { label: 'Entry points', value: entryPoints.length },
  ];

  return (
    <div className="ws-canvas-frame">
      <div className="flex flex-wrap items-end justify-between gap-2">
        <div>
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-[12px] font-semibold uppercase tracking-[0.14em] text-muted">
              Story &middot; scope
            </span>
            <InspectSwitcher {...props} />
          </div>
          <div className="mt-1 font-mono text-[18px] text-ink">
            {blueprint?.name || 'This project'}
          </div>
        </div>
        <p className="max-w-[420px] text-[12.5px] leading-4 text-muted">
          Nothing is selected. This is the intended stack, the real counts and where execution can
          begin.
        </p>
      </div>

      <div className="mt-3 grid gap-3 lg:grid-cols-[minmax(0,1fr)_minmax(0,1.2fr)]">
        <section className="rounded-xl border border-line bg-panel p-3">
          <div className="mb-2 flex items-center gap-2">
            <Layers className="h-3.5 w-3.5 text-accent" aria-hidden="true" />
            <span className="text-[13px] text-ink">Architecture</span>
          </div>
          {blueprint ? (
            <dl className="space-y-1.5">
              {[
                ['Name', blueprint.name],
                ['Language', blueprint.language],
                ['Framework', blueprint.framework],
                ['Database', blueprint.database],
                ['Notes', blueprint.notes],
              ].map(([label, value]) =>
                value ? (
                  <div key={label} className="flex gap-2 text-[12.5px] leading-5">
                    <dt className="w-24 shrink-0 text-[11px] uppercase tracking-[0.1em] text-faint">
                      {label}
                    </dt>
                    <dd className="min-w-0 flex-1 break-words text-ink">{value}</dd>
                  </div>
                ) : null
              )}
            </dl>
          ) : (
            <InlineEmpty
              title="No blueprint saved"
              detail="This scope was scanned from existing code; its intended stack was never authored."
            />
          )}
        </section>

        <section className="rounded-xl border border-line bg-panel p-3">
          <div className="mb-2 flex items-center gap-2">
            <ListTree className="h-3.5 w-3.5 text-info" aria-hidden="true" />
            <span className="text-[13px] text-ink">Counts</span>
          </div>
          <div className="grid grid-cols-2 gap-2">
            {counts.map(({ label, value }) => (
              <div key={label} className="rounded-md bg-surface px-2.5 py-2">
                <div className="font-mono text-[18px] text-ink">{value}</div>
                <div className="text-[11px] uppercase tracking-[0.1em] text-faint">{label}</div>
              </div>
            ))}
          </div>
        </section>
      </div>

      <section className="mt-3 overflow-hidden rounded-xl border border-line bg-panel">
        <div className="flex items-center gap-2 border-b border-line px-3 py-2">
          <Boxes className="h-3.5 w-3.5 text-info" aria-hidden="true" />
          <span className="text-[13px] text-ink">Blueprint overview</span>
          <span className="ml-auto font-mono text-[11px] text-faint">
            {drafts.length} drafts &middot; {schemas.length} schemas
          </span>
        </div>
        <div className="grid gap-3 p-3 md:grid-cols-2">
          <div>
            <div className="mb-1.5 text-[10.5px] uppercase tracking-[0.12em] text-faint">
              Entry drafts <span className="font-mono">{drafts.filter((draft) => isEntryDraft(draft, drafts)).length}</span>
            </div>
            <div className="space-y-1">
              {drafts.length ? (
                [...drafts]
                  .sort((left, right) => Number(isEntryDraft(right, drafts)) - Number(isEntryDraft(left, drafts)))
                  .map((draft) => (
                    <div key={draft.id} className="flex items-center gap-1">
                    <button
                      type="button"
                      onClick={() => props.onSelectDraft(draft.id, false)}
                      className="flex min-w-0 flex-1 items-center justify-between gap-2 rounded-md border border-line bg-surface px-2.5 py-1.5 text-left transition-colors hover:border-accent/40 hover:bg-accent/[0.06] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                    >
                      <span className="min-w-0">
                        <span className="block truncate font-mono text-[12.5px] text-ink">{draft.name}</span>
                        <span className="block truncate font-mono text-[10.5px] text-faint">
                          {draft.module || 'no module'} &middot; {draft.steps.length} steps
                        </span>
                      </span>
                      <span className="flex shrink-0 gap-1">
                        {isEntryDraft(draft, drafts) ? <Badge tone="accent">entry</Badge> : null}
                        <Badge tone="info">{draft.kind || 'draft'}</Badge>
                      </span>
                    </button>
                    <AnnotateTargetButton
                      targetKind="draft"
                      targetId={draft.id}
                      targetName={draft.name}
                      className="shrink-0"
                    />
                    </div>
                  ))
              ) : (
                <p className="px-1 text-[12px] text-faint">No draft blocks in this scope.</p>
              )}
            </div>
          </div>
          <div>
            <div className="mb-1.5 text-[10.5px] uppercase tracking-[0.12em] text-faint">
              Schema blocks <span className="font-mono">{schemas.length}</span>
            </div>
            <div className="space-y-1">
              {schemas.length ? (
                schemas.map((schema) => (
                  <div key={schema.id} className="flex items-center gap-1">
                  <button
                    type="button"
                    onClick={() => props.onSelectSchema(schema.id, false)}
                    className="flex min-w-0 flex-1 items-center justify-between gap-2 rounded-md border border-line bg-surface px-2.5 py-1.5 text-left transition-colors hover:border-accent/40 hover:bg-accent/[0.06] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                  >
                    <span className="min-w-0">
                      <span className="block truncate font-mono text-[12.5px] text-ink">{schema.name}</span>
                      <span className="block truncate font-mono text-[10.5px] text-faint">
                        {schema.fields.length} fields &middot; {schema.relations.length} relations
                      </span>
                    </span>
                    <Badge tone="info">{schema.name.slice(0, 1).toUpperCase()}</Badge>
                  </button>
                  <AnnotateTargetButton
                    targetKind="schema"
                    targetId={schema.id}
                    targetName={schema.name}
                    className="shrink-0"
                  />
                  </div>
                ))
              ) : (
                <p className="px-1 text-[12px] text-faint">No schema blocks in this scope.</p>
              )}
            </div>
          </div>
        </div>
      </section>

      <section className="mt-3 overflow-hidden rounded-xl border border-line bg-panel">
        <div className="flex items-center gap-2 border-b border-line px-3 py-2">
          <Sparkles className="h-3.5 w-3.5 text-ok" aria-hidden="true" />
          <span className="text-[13px] text-ink">Entry points</span>
          <span className="ml-auto font-mono text-[11px] text-faint">{entryPoints.length}</span>
        </div>
        <div className="grid gap-1.5 p-3 sm:grid-cols-2">
          {shown.length ? (
            shown.map((fn: FnRecord) => (
              <button
                key={fn.id}
                type="button"
                onClick={() => props.onSelect(fn.id)}
                className="flex items-center justify-between gap-2 rounded-md border border-line bg-surface px-2.5 py-1.5 text-left transition-colors hover:border-ok/40 hover:bg-ok/[0.05] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
              >
                <span className="min-w-0">
                  <span className="block truncate font-mono text-[12.5px] text-ink">{fn.name}()</span>
                  <span className="block truncate font-mono text-[10.5px] text-faint">{fn.module}</span>
                </span>
                <span className="shrink-0 font-mono text-[11px] text-faint">{fn.steps.length} steps</span>
              </button>
            ))
          ) : (
            <p className="text-[12px] text-faint">No entry-point candidates in this scope.</p>
          )}
        </div>
        {hidden > 0 ? (
          <p className="px-3 pb-2 text-[11.5px] text-faint">
            {hidden} more entry point{hidden === 1 ? '' : 's'} hidden; pick one in the explorer.
          </p>
        ) : null}
      </section>
    </div>
  );
}
