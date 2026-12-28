import React, { useState } from 'react';
import { Boxes, FileCode, GitBranch, ListTree, Route } from 'lucide-react';
import Badge from '../components/Badge';
import { draftSchemaTargets, schemaNeighbourhood } from '../state/selection';
import type { CanvasSelection } from '../state/selection';
import { linksForSchema } from '../schemas/schemaLinks';
import type { DraftFnRecord, FnRecord, SchemaRecord } from '../types/index';
import { signature } from './helpers';
import InspectSwitcher from './InspectSwitcher';
import { InlineEmpty } from './Panels';
import { LinkedFunctions } from './SchemaLinkList';
import type { CanvasViewProps } from './props';

/** Split canvas panes for a Schema Block, a draft block and scope mode. */

function constraintText(value: unknown): string {
  return typeof value === 'string' ? value : JSON.stringify(value);
}

function PaneHeading({
  eyebrow,
  badge,
  title,
  right,
  props,
}: {
  eyebrow: string;
  badge: React.ReactNode;
  title: string;
  right?: React.ReactNode;
  props: CanvasViewProps;
}) {
  return (
    <div className="flex flex-wrap items-end justify-between gap-2">
      <div>
        <div className="flex flex-wrap items-center gap-2">
          <span className="text-[12px] font-semibold uppercase tracking-[0.14em] text-muted">
            {eyebrow}
          </span>
          {badge}
          <InspectSwitcher {...props} />
        </div>
        <div className="mt-1 break-words font-mono text-[18px] text-ink">{title}</div>
      </div>
      {right ? <span className="font-mono text-[11.5px] text-muted">{right}</span> : null}
    </div>
  );
}

/** Schema mode: declared shape on the left, the things that point at it on the right. */
export function SplitSchemaPane(props: CanvasViewProps & { schema: SchemaRecord }) {
  const { schema, schemas, drafts } = props;
  const neighbourhood = schemaNeighbourhood(schema, schemas, drafts);
  const scannedLinks = linksForSchema(props.schemaLinks, schema.id);
  const sourceFile = (schema as SchemaRecord & { sourceFile?: string }).sourceFile;

  return (
    <div className="ws-canvas-frame">
      <PaneHeading
        eyebrow="Split \u00b7 schema"
        badge={<Badge tone="accent">schema</Badge>}
        title={schema.name}
        right={schema.id}
        props={props}
      />

      <div className="mt-3 grid gap-3 lg:grid-cols-2">
        <section className="overflow-hidden rounded-xl border border-line bg-surface">
          <div className="flex items-center gap-2 border-b border-line px-3 py-2">
            <ListTree className="h-3.5 w-3.5 text-info" aria-hidden="true" />
            <span className="text-[13px] text-ink">Fields</span>
            <span className="ml-auto font-mono text-[11px] text-faint">
              {schema.fields.length}
            </span>
          </div>
          <div className="space-y-1.5 p-3">
            {schema.fields.length ? (
              schema.fields.map((field, index) => (
                <div key={field.id || `${field.name}-${index}`} className="rounded-md bg-panel px-2.5 py-1.5">
                  <div className="flex items-center justify-between gap-2">
                    <span className="truncate font-mono text-[13px] text-ink">{field.name}</span>
                    <div className="flex shrink-0 items-center gap-1">
                      <Badge tone="info">{field.fieldType}</Badge>
                      <Badge tone={field.required ? 'warn' : 'neutral'}>
                        {field.required ? 'required' : 'optional'}
                      </Badge>
                    </div>
                  </div>
                  {Object.keys(field.constraints || {}).length ? (
                    <div className="mt-1 flex flex-wrap gap-1">
                      {Object.entries(field.constraints).map(([constraint, value]) => (
                        <span
                          key={constraint}
                          className="rounded border border-line-strong px-1.5 py-0.5 font-mono text-[10.5px] text-muted"
                        >
                          {constraint}: {constraintText(value)}
                        </span>
                      ))}
                    </div>
                  ) : null}
                </div>
              ))
            ) : (
              <InlineEmpty title="No fields" detail="This schema has no declared fields yet." />
            )}

            <div className="mt-3 flex items-center gap-2">
              <GitBranch className="h-3.5 w-3.5 text-accent" aria-hidden="true" />
              <span className="text-[13px] text-ink">Relations</span>
              <span className="font-mono text-[11px] text-faint">{schema.relations.length}</span>
            </div>
            {schema.relations.length ? (
              schema.relations.map((relation, index) => {
                const target = schemas.find((entry) => entry.id === relation.targetSchemaId);
                return (
                  <div
                    key={relation.id || `${relation.targetSchemaId}-${index}`}
                    className="flex items-center justify-between gap-2 rounded-md bg-panel px-2.5 py-1.5"
                  >
                    <span className="truncate font-mono text-[12px] text-muted">
                      {relation.label ? `${relation.label} \u00b7 ` : ''}
                      {target?.name ?? relation.targetSchemaId}
                    </span>
                    <Badge tone="accent">{relation.kind || 'link'}</Badge>
                  </div>
                );
              })
            ) : (
              <InlineEmpty title="No relations" detail="No outgoing schema relation is recorded." />
            )}
          </div>
        </section>

        <section className="rounded-xl border border-line bg-panel">
          <div className="flex items-center gap-2 border-b border-line px-3 py-2">
            <Route className="h-3.5 w-3.5 text-accent" aria-hidden="true" />
            <span className="text-[13px] text-ink">Referenced by</span>
            <span className="ml-auto font-mono text-[11px] text-faint">
              {neighbourhood.inbound.length + neighbourhood.drafts.length + scannedLinks.length}
            </span>
          </div>
          <div className="space-y-1.5 p-3">
            {neighbourhood.inbound.map((referrer) => {
              const relation = referrer.relations.find(
                (entry) => entry.targetSchemaId === schema.id
              );
              return (
                <button
                  key={referrer.id}
                  type="button"
                  onClick={() => props.onSelectSchema(referrer.id, false)}
                  className="flex w-full items-center justify-between gap-2 rounded-md border border-line bg-surface px-2.5 py-1.5 text-left transition-colors hover:border-accent/40 hover:bg-accent/[0.06] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                >
                  <span className="truncate font-mono text-[12.5px] text-ink">{referrer.name}</span>
                  <Badge tone="neutral">{relation?.kind || 'schema'}</Badge>
                </button>
              );
            })}
            {neighbourhood.drafts.map(({ draft, kinds }) => (
              <button
                key={draft.id}
                type="button"
                onClick={() => props.onSelectDraft(draft.id, false)}
                className="flex w-full items-center justify-between gap-2 rounded-md border border-line bg-surface px-2.5 py-1.5 text-left transition-colors hover:border-accent/40 hover:bg-accent/[0.06] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
              >
                <span className="truncate font-mono text-[12.5px] text-ink">{draft.name}</span>
                <span className="flex shrink-0 flex-wrap justify-end gap-1">
                  {kinds.length ? (
                    kinds.map((kind) => <Badge key={kind} tone="info">{kind}</Badge>)
                  ) : (
                    <Badge tone="neutral">draft</Badge>
                  )}
                </span>
              </button>
            ))}
            {!neighbourhood.inbound.length && !neighbourhood.drafts.length ? (
              <InlineEmpty
                title="Nothing references this schema"
                detail="No schema relation or draft edge points here yet."
              />
            ) : null}

            <div className="mt-3 border-t border-line pt-2.5">
              <LinkedFunctions
                links={props.schemaLinks}
                schemaId={schema.id}
                functions={props.graph.functions}
                onSelect={props.onSelect}
              />
            </div>

            {sourceFile ? (
              <div className="mt-2 flex items-center gap-2 rounded-md border border-dashed border-line-strong px-2.5 py-1.5 font-mono text-[11.5px] text-muted">
                <FileCode className="h-3 w-3 shrink-0" aria-hidden="true" />
                <span className="truncate">{sourceFile}</span>
              </div>
            ) : null}
          </div>
        </section>
      </div>
    </div>
  );
}

/** Draft mode: the authored narrative on the left, its schema wires on the right. */
export function SplitDraftPane(props: CanvasViewProps & { draft: DraftFnRecord }) {
  const { draft, schemas } = props;
  const targets = draftSchemaTargets(draft, schemas);
  const kindsByTarget = new Map<string, string[]>();
  for (const edge of draft.edges || []) {
    if (!edge.targetSchemaId) continue;
    const kinds = kindsByTarget.get(edge.targetSchemaId) ?? [];
    const kind = String(edge.kind ?? '').trim();
    if (kind && !kinds.includes(kind)) kinds.push(kind);
    kindsByTarget.set(edge.targetSchemaId, kinds);
  }

  return (
    <div className="ws-canvas-frame">
      <PaneHeading
        eyebrow="Split \u00b7 draft"
        badge={<Badge tone="info">draft</Badge>}
        title={draft.name}
        right={draft.kind}
        props={props}
      />

      <div className="mt-3 grid gap-3 lg:grid-cols-2">
        <section className="overflow-hidden rounded-xl border border-line bg-surface">
          <div className="flex items-center gap-2 border-b border-line px-3 py-2">
            <ListTree className="h-3.5 w-3.5 text-info" aria-hidden="true" />
            <span className="text-[13px] text-ink">Inputs, steps and returns</span>
          </div>
          <div className="space-y-2 p-3">
            <div className="flex items-center gap-2 text-[12px] uppercase tracking-[0.12em] text-muted">
              Inputs <span className="font-mono">{draft.inputs.length}</span>
            </div>
            {draft.inputs.length ? (
              draft.inputs.map((input, index) => (
                <div
                  key={input.id || `${input.name}-${index}`}
                  className="flex items-center justify-between gap-2 rounded-md bg-panel px-2.5 py-1.5"
                >
                  <span className="truncate font-mono text-[12.5px] text-ink">{input.name}</span>
                  <span className="flex shrink-0 items-center gap-1">
                    <Badge tone="info">{input.fieldType}</Badge>
                    <Badge tone={input.required ? 'warn' : 'neutral'}>
                      {input.required ? 'required' : 'optional'}
                    </Badge>
                  </span>
                </div>
              ))
            ) : (
              <InlineEmpty title="No inputs" detail="This draft declares no typed inputs." />
            )}

            <div className="mt-2 flex items-center gap-2 text-[12px] uppercase tracking-[0.12em] text-muted">
              Steps <span className="font-mono">{draft.steps.length}</span>
            </div>
            {draft.steps.length ? (
              draft.steps.map((step, index) => (
                <div key={step.id || `${step.title}-${index}`} className="rounded-md bg-panel px-2.5 py-1.5">
                  <div className="flex items-center gap-2">
                    <span className="font-mono text-[10.5px] text-faint">{index + 1}</span>
                    <span className="truncate text-[12.5px] text-ink">{step.title}</span>
                  </div>
                  {step.detail ? (
                    <p className="mt-0.5 text-[11.5px] leading-4 text-muted">{step.detail}</p>
                  ) : null}
                </div>
              ))
            ) : (
              <InlineEmpty title="No steps" detail="This draft has no narrative steps yet." />
            )}

            <div className="mt-2 flex items-center gap-2 text-[12px] uppercase tracking-[0.12em] text-muted">
              Returns
            </div>
            <div className="rounded-md border border-ok/20 bg-ok/[0.06] px-2.5 py-1.5 font-mono text-[12px] text-ok">
              {draft.returns || 'unspecified'}
            </div>
            <div className="mt-2 flex items-center gap-2 text-[12px] uppercase tracking-[0.12em] text-muted">
              Errors <span className="font-mono">{draft.errors.length}</span>
            </div>
            {draft.errors.length ? (
              draft.errors.map((error, index) => (
                <div key={`${error}-${index}`} className="rounded-md border border-err/20 bg-err/[0.04] px-2.5 py-1 font-mono text-[11.5px] text-err">
                  {error}
                </div>
              ))
            ) : (
              <InlineEmpty title="No errors" detail="This draft declares no error paths." />
            )}
          </div>
        </section>

        <section className="rounded-xl border border-line bg-panel">
          <div className="flex items-center gap-2 border-b border-line px-3 py-2">
            <Boxes className="h-3.5 w-3.5 text-accent" aria-hidden="true" />
            <span className="text-[13px] text-ink">Schema targets</span>
            <span className="ml-auto font-mono text-[11px] text-faint">{targets.length}</span>
          </div>
          <div className="space-y-1.5 p-3">
            {targets.length ? (
              targets.map((target) => (
                <button
                  key={target.id}
                  type="button"
                  onClick={() => props.onSelectSchema(target.id, false)}
                  className="flex w-full items-center justify-between gap-2 rounded-md border border-line bg-surface px-2.5 py-1.5 text-left transition-colors hover:border-accent/40 hover:bg-accent/[0.06] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                >
                  <span className="truncate font-mono text-[12.5px] text-ink">{target.name}</span>
                  <span className="flex shrink-0 flex-wrap justify-end gap-1">
                    {(kindsByTarget.get(target.id) ?? []).map((kind) => (
                      <Badge key={kind} tone="info">{kind}</Badge>
                    ))}
                  </span>
                </button>
              ))
            ) : (
              <InlineEmpty
                title="No schema targets"
                detail="This draft has no wires to a Schema Block yet."
              />
            )}
          </div>
        </section>
      </div>
    </div>
  );
}

/** Scope mode: one grouped list, a hover/focus preview, and a click to inspect. */
export function SplitScopePane(props: CanvasViewProps) {
  const { graph, schemas, drafts } = props;
  const [preview, setPreview] = useState<CanvasSelection>(null);

  const modules = new Map<string, FnRecord[]>();
  for (const fn of graph.functions || []) {
    const key = fn.module || 'ungrouped';
    modules.set(key, [...(modules.get(key) ?? []), fn]);
  }
  const grouped = [...modules.entries()]
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([name, entries]) => [
      name,
      [...entries].sort((a, b) => a.name.localeCompare(b.name)),
    ] as const);

  const previewFn =
    preview?.kind === 'fn'
      ? graph.functions.find((fn) => fn.id === preview.id) ?? null
      : null;
  const previewSchema =
    preview?.kind === 'schema'
      ? schemas.find((schema) => schema.id === preview.id) ?? null
      : null;
  const previewDraft =
    preview?.kind === 'draft'
      ? drafts.find((draft) => draft.id === preview.id) ?? null
      : null;

  const hover = (selection: CanvasSelection) => ({
    onMouseEnter: () => setPreview(selection),
    onFocus: () => setPreview(selection),
  });

  const itemClass =
    'w-full rounded-md border border-line bg-surface px-2.5 py-1.5 text-left transition-colors hover:border-accent/40 hover:bg-accent/[0.06] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50';

  return (
    <div className="ws-canvas-frame">
      <div className="flex flex-wrap items-end justify-between gap-2">
        <div>
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-[12px] font-semibold uppercase tracking-[0.14em] text-muted">
              Split &middot; scope
            </span>
            <InspectSwitcher {...props} />
          </div>
          <div className="mt-1 font-mono text-[18px] text-ink">Everything in this scope</div>
        </div>
        <p className="max-w-[420px] text-[12.5px] leading-4 text-muted">
          Hover to preview, click to inspect. Schemas, drafts and functions are grouped below.
        </p>
      </div>

      <div className="mt-3 grid gap-3 lg:grid-cols-[minmax(0,1fr)_minmax(0,1fr)]">
        <section className="max-h-[70vh] space-y-4 overflow-auto rounded-xl border border-line bg-panel p-3">
          <div>
            <div className="mb-1.5 flex items-center gap-2 text-[12px] uppercase tracking-[0.12em] text-muted">
              Schemas <span className="font-mono">{schemas.length}</span>
            </div>
            <div className="space-y-1">
              {schemas.length ? (
                schemas.map((schema) => (
                  <button
                    key={schema.id}
                    type="button"
                    {...hover({ kind: 'schema', id: schema.id })}
                    onClick={() => props.onSelectSchema(schema.id, false)}
                    className={itemClass}
                  >
                    <span className="flex items-center justify-between gap-2">
                      <span className="truncate font-mono text-[12.5px] text-ink">{schema.name}</span>
                      <span className="font-mono text-[11px] text-faint">
                        {schema.fields.length} fields
                      </span>
                    </span>
                  </button>
                ))
              ) : (
                <p className="px-1 text-[12px] text-faint">No schemas in this scope.</p>
              )}
            </div>
          </div>

          <div>
            <div className="mb-1.5 flex items-center gap-2 text-[12px] uppercase tracking-[0.12em] text-muted">
              Drafts <span className="font-mono">{drafts.length}</span>
            </div>
            <div className="space-y-1">
              {drafts.length ? (
                drafts.map((draft) => (
                  <button
                    key={draft.id}
                    type="button"
                    {...hover({ kind: 'draft', id: draft.id })}
                    onClick={() => props.onSelectDraft(draft.id, false)}
                    className={itemClass}
                  >
                    <span className="flex items-center justify-between gap-2">
                      <span className="truncate font-mono text-[12.5px] text-ink">{draft.name}</span>
                      <span className="font-mono text-[11px] text-faint">{draft.kind}</span>
                    </span>
                  </button>
                ))
              ) : (
                <p className="px-1 text-[12px] text-faint">No draft functions in this scope.</p>
              )}
            </div>
          </div>

          <div>
            <div className="mb-1.5 flex items-center gap-2 text-[12px] uppercase tracking-[0.12em] text-muted">
              Functions <span className="font-mono">{graph.functions.length}</span>
            </div>
            {grouped.length ? (
              grouped.map(([module, entries]) => (
                <div key={module} className="mb-2">
                  <div className="mb-1 truncate font-mono text-[11px] text-faint">{module}</div>
                  <div className="space-y-1">
                    {entries.map((fn) => (
                      <button
                        key={fn.id}
                        type="button"
                        {...hover({ kind: 'fn', id: fn.id })}
                        onClick={() => props.onSelect(fn.id)}
                        className={itemClass}
                      >
                        <span className="flex items-center justify-between gap-2">
                          <span className="truncate font-mono text-[12.5px] text-ink">
                            {fn.name}()
                          </span>
                          <span className="font-mono text-[11px] text-faint">
                            {fn.steps.length} steps
                          </span>
                        </span>
                      </button>
                    ))}
                  </div>
                </div>
              ))
            ) : (
              <p className="px-1 text-[12px] text-faint">No scanned functions in this scope.</p>
            )}
          </div>
        </section>

        <section className="rounded-xl border border-line bg-panel p-3">
          <div className="mb-2 text-[12px] uppercase tracking-[0.12em] text-muted">Preview</div>
          {previewFn ? (
            <div>
              <div className="break-words font-mono text-[15px] text-ink">{signature(previewFn)}</div>
              <p className="mt-1.5 text-[13px] leading-5 text-muted">
                {previewFn.description || 'No description in the manifest.'}
              </p>
              <p className="mt-2 font-mono text-[11.5px] text-faint">
                {previewFn.filePath}:{previewFn.line} &middot; {previewFn.steps.length} steps
              </p>
            </div>
          ) : previewSchema ? (
            <div>
              <div className="font-mono text-[15px] text-ink">{previewSchema.name}</div>
              {previewSchema.description ? (
                <p className="mt-1.5 text-[13px] leading-5 text-muted">{previewSchema.description}</p>
              ) : null}
              <div className="mt-2 space-y-1">
                {previewSchema.fields.map((field, index) => (
                  <div
                    key={field.id || `${field.name}-${index}`}
                    className="flex items-center justify-between gap-2 rounded border border-line bg-surface px-2 py-1 font-mono text-[11.5px]"
                  >
                    <span className="text-ink">{field.name}</span>
                    <span className="text-info">{field.fieldType}</span>
                  </div>
                ))}
              </div>
              <p className="mt-2 font-mono text-[11.5px] text-faint">
                {previewSchema.fields.length} fields &middot; {previewSchema.relations.length} relations
              </p>
            </div>
          ) : previewDraft ? (
            <div>
              <div className="font-mono text-[15px] text-ink">{previewDraft.name}</div>
              <p className="mt-1 text-[12px] text-muted">{previewDraft.kind}</p>
              {previewDraft.description ? (
                <p className="mt-1.5 text-[13px] leading-5 text-muted">{previewDraft.description}</p>
              ) : null}
              <p className="mt-2 font-mono text-[11.5px] text-faint">
                {previewDraft.inputs.length} inputs &middot; {previewDraft.steps.length} steps &middot;{' '}
                {previewDraft.edges.length} edges
              </p>
            </div>
          ) : (
            <InlineEmpty
              title="Nothing previewed"
              detail="Hover or focus an item in the list to preview it here."
            />
          )}
        </section>
      </div>
    </div>
  );
}
