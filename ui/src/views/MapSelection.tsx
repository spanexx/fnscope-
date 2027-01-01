import React from 'react';
import { ArrowDownLeft, ArrowUpRight, Crosshair } from 'lucide-react';
import Badge from '../components/Badge';
import { AnnotateTargetButton, type AnnotationTargetKind } from '../annotations/AnnotationsContext';
import { schemaNeighbourhood } from '../state/selection';
import type { DraftNeighbour } from '../state/selection';
import type { FnRecord, SchemaRecord } from '../types/index';
import InspectSwitcher from './InspectSwitcher';
import { InlineEmpty } from './Panels';
import { LinkedFunctions } from './SchemaLinkList';
import type { CanvasViewProps } from './props';

/** Writes are the edges that change a row; reads leave it alone. */
const WRITE_KINDS = new Set(['mutates', 'creates', 'deletes']);
const READ_KINDS = new Set(['reads']);

function hasKind(neighbour: DraftNeighbour, kinds: Set<string>): boolean {
  return neighbour.kinds.some((kind) => kinds.has(kind.toLowerCase()));
}

function SideHeading({
  icon,
  label,
  count,
  tone,
}: {
  icon: React.ReactNode;
  label: string;
  count: number;
  tone: string;
}) {
  return (
    <div className={`mb-2 flex items-center gap-1.5 text-[12px] uppercase tracking-[0.12em] ${tone}`}>
      {icon}
      {label} <span className="font-mono">{count}</span>
    </div>
  );
}

function NeighbourButton({
  name,
  badge,
  onClick,
  annotate,
}: {
  name: string;
  badge: React.ReactNode;
  onClick: () => void;
  annotate?: { kind: AnnotationTargetKind; id: string; name: string };
}) {
  return (
    <div className="flex items-center gap-1">
      <button
        type="button"
        onClick={onClick}
        className="flex min-w-0 flex-1 items-center justify-between gap-2 rounded-lg border border-line bg-panel p-2.5 text-left transition-colors hover:border-accent/40 hover:bg-accent/[0.05] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
      >
        <span className="truncate font-mono text-[13px] text-ink">{name}</span>
        {badge}
      </button>
      {annotate ? (
        <AnnotateTargetButton
          targetKind={annotate.kind}
          targetId={annotate.id}
          targetName={annotate.name}
          className="shrink-0"
        />
      ) : null}
    </div>
  );
}

/** 1-Hop in schema mode: inbound writes on the left, outbound reads on the right. */
export function SchemaMapPane(props: CanvasViewProps & { schema: SchemaRecord }) {
  const { schema, schemas, drafts } = props;
  const neighbourhood = schemaNeighbourhood(schema, schemas, drafts);
  const writers = neighbourhood.drafts.filter((entry) => hasKind(entry, WRITE_KINDS));
  const readers = neighbourhood.drafts.filter((entry) => hasKind(entry, READ_KINDS));

  return (
    <div className="ws-canvas-frame">
      <div className="flex flex-wrap items-end justify-between gap-2">
        <div>
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-[12px] font-semibold uppercase tracking-[0.14em] text-muted">
              1-Hop &middot; schema
            </span>
            <Badge tone="accent">schema</Badge>
            <InspectSwitcher {...props} />
          </div>
          <div className="mt-1 font-mono text-[18px] text-ink">{schema.name}</div>
        </div>
        <p className="max-w-[420px] text-[12.5px] leading-4 text-muted">
          Inbound relations and writing drafts sit on the left; outbound relations and reading
          drafts on the right.
        </p>
      </div>

      <div className="mt-4 grid items-start gap-3 lg:grid-cols-[1fr_1.25fr_1fr]">
        <div>
          <SideHeading
            icon={<ArrowDownLeft className="h-3 w-3 text-info" aria-hidden="true" />}
            label="Inbound"
            count={neighbourhood.inbound.length + writers.length}
            tone="text-muted"
          />
          <div className="space-y-2">
            {neighbourhood.inbound.map((referrer) => {
              const relation = referrer.relations.find(
                (entry) => entry.targetSchemaId === schema.id
              );
              return (
                <NeighbourButton
                  key={referrer.id}
                  name={referrer.name}
                  badge={<Badge tone="neutral">{relation?.kind || 'relation'}</Badge>}
                  onClick={() => props.onSelectSchema(referrer.id, false)}
                  annotate={{ kind: 'schema', id: referrer.id, name: referrer.name }}
                />
              );
            })}
            {writers.map(({ draft, kinds }) => (
              <NeighbourButton
                key={`draft-${draft.id}`}
                name={draft.name}
                badge={
                  <span className="flex shrink-0 gap-1">
                    {kinds.map((kind) => (
                      <Badge key={kind} tone="warn">
                        {kind}
                      </Badge>
                    ))}
                  </span>
                }
                onClick={() => props.onSelectDraft(draft.id, false)}
                annotate={{ kind: 'draft', id: draft.id, name: draft.name }}
              />
            ))}
            {!neighbourhood.inbound.length && !writers.length ? (
              <div className="rounded-lg border border-dashed border-line-strong px-3 py-6 text-center text-[12px] text-faint">
                No inbound relations or writing drafts
              </div>
            ) : null}
          </div>
        </div>

        <div>
          <div className="mb-2 flex items-center gap-1.5 text-[12px] uppercase tracking-[0.12em] text-accent">
            <Crosshair className="h-3 w-3" aria-hidden="true" />
            Current schema
          </div>
          <div className="rounded-xl border border-accent/40 bg-accent/[0.06] p-4">
            <div className="flex flex-wrap gap-1">
              <Badge tone="accent">{schema.fields.length} fields</Badge>
              <Badge tone="neutral">{schema.relations.length} relations</Badge>
            </div>
            <div className="mt-2 flex flex-wrap items-center justify-between gap-2">
              <span className="break-words font-mono text-[16px] leading-6 text-ink">
                {schema.name}
              </span>
              <AnnotateTargetButton
                targetKind="schema"
                targetId={schema.id}
                targetName={schema.name}
                showLabel
              />
            </div>
            {schema.description ? (
              <p className="mt-2 text-[13px] leading-5 text-muted">{schema.description}</p>
            ) : null}
            <div className="mt-3 max-h-[36vh] space-y-1 overflow-auto">
              {schema.fields.map((field, index) => (
                <div
                  key={field.id || `${field.name}-${index}`}
                  className="rounded border border-line bg-panel px-2 py-1"
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className="truncate font-mono text-[12px] text-ink">{field.name}</span>
                    <span className="font-mono text-[11px] text-info">{field.fieldType}</span>
                  </div>
                  {Object.keys(field.constraints || {}).length ? (
                    <div className="mt-0.5 flex flex-wrap gap-1">
                      {Object.entries(field.constraints).map(([key, value]) => (
                        <span key={key} className="font-mono text-[10.5px] text-muted">
                          {key}: {typeof value === 'string' ? value : JSON.stringify(value)}
                        </span>
                      ))}
                    </div>
                  ) : null}
                </div>
              ))}
              {!schema.fields.length ? (
                <p className="text-[12px] text-faint">This schema declares no fields.</p>
              ) : null}
            </div>
          </div>
        </div>

        <div>
          <SideHeading
            icon={<ArrowUpRight className="h-3 w-3 text-ok" aria-hidden="true" />}
            label="Outbound"
            count={neighbourhood.outbound.length + readers.length}
            tone="text-muted"
          />
          <div className="space-y-2">
            {neighbourhood.outbound.map((target) => {
              const relation = schema.relations.find(
                (entry) => entry.targetSchemaId === target.id
              );
              return (
                <NeighbourButton
                  key={target.id}
                  name={target.name}
                  badge={<Badge tone="neutral">{relation?.kind || 'relation'}</Badge>}
                  onClick={() => props.onSelectSchema(target.id, false)}
                  annotate={{ kind: 'schema', id: target.id, name: target.name }}
                />
              );
            })}
            {readers.map(({ draft, kinds }) => (
              <NeighbourButton
                key={`draft-${draft.id}`}
                name={draft.name}
                badge={
                  <span className="flex shrink-0 gap-1">
                    {kinds.map((kind) => (
                      <Badge key={kind} tone="ok">
                        {kind}
                      </Badge>
                    ))}
                  </span>
                }
                onClick={() => props.onSelectDraft(draft.id, false)}
                annotate={{ kind: 'draft', id: draft.id, name: draft.name }}
              />
            ))}
            {!neighbourhood.outbound.length && !readers.length ? (
              <div className="rounded-lg border border-dashed border-line-strong px-3 py-6 text-center text-[12px] text-faint">
                No outbound relations or reading drafts
              </div>
            ) : null}
          </div>
        </div>
      </div>

      <div className="mt-3 rounded-xl border border-line bg-panel p-3">
        <LinkedFunctions
          links={props.schemaLinks}
          schemaId={schema.id}
          functions={props.graph.functions}
          onSelect={props.onSelect}
        />
      </div>
    </div>
  );
}

function PickerGroup({
  title,
  count,
  children,
}: {
  title: string;
  count: number;
  children: React.ReactNode;
}) {
  return (
    <section className="rounded-xl border border-line bg-panel p-3">
      <div className="mb-2 flex items-center gap-2 text-[12px] uppercase tracking-[0.12em] text-muted">
        {title} <span className="font-mono">{count}</span>
      </div>
      <div className="max-h-[56vh] space-y-1 overflow-auto">{children}</div>
    </section>
  );
}

/** Scope mode: a centered picker instead of a fake call neighbourhood. */
export function ScopeMapPicker(props: CanvasViewProps) {
  const { graph, schemas, drafts } = props;
  const itemClass =
    'flex w-full items-center justify-between gap-2 rounded-md border border-line bg-surface px-2.5 py-1.5 text-left transition-colors hover:border-accent/40 hover:bg-accent/[0.06] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50';

  return (
    <div className="ws-canvas-frame">
      <div className="flex flex-wrap items-end justify-between gap-2">
        <div>
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-[12px] font-semibold uppercase tracking-[0.14em] text-muted">
              1-Hop &middot; scope
            </span>
            <InspectSwitcher {...props} />
          </div>
          <div className="mt-1 font-mono text-[18px] text-ink">Choose a neighbour to inspect</div>
        </div>
        <p className="max-w-[420px] text-[12.5px] leading-4 text-muted">
          Pick a function for its call neighbourhood, or a schema for its relation and draft
          neighbourhood.
        </p>
      </div>

      <div className="mx-auto mt-6 grid max-w-[860px] gap-3 md:grid-cols-2">
        <PickerGroup title="Functions" count={graph.functions.length}>
          {graph.functions.length ? (
            graph.functions.map((fn: FnRecord) => (
              <div key={fn.id} className="flex items-center gap-1">
                <button
                  type="button"
                  onClick={() => props.onSelect(fn.id)}
                  className={`${itemClass} min-w-0 flex-1`}
                >
                  <span className="min-w-0">
                    <span className="block truncate font-mono text-[12.5px] text-ink">{fn.name}()</span>
                    <span className="block truncate font-mono text-[10.5px] text-faint">{fn.module}</span>
                  </span>
                  <span className="shrink-0 font-mono text-[11px] text-faint">{fn.steps.length} steps</span>
                </button>
                <AnnotateTargetButton
                  targetKind="function"
                  targetId={fn.id}
                  targetName={fn.name}
                  className="shrink-0"
                />
              </div>
            ))
          ) : (
            <p className="px-1 text-[12px] text-faint">No scanned functions.</p>
          )}
        </PickerGroup>

        <PickerGroup title="Schemas" count={schemas.length}>
          {schemas.length ? (
            schemas.map((schema) => (
              <div key={schema.id} className="flex items-center gap-1">
                <button
                  type="button"
                  onClick={() => props.onSelectSchema(schema.id, false)}
                  className={`${itemClass} min-w-0 flex-1`}
                >
                  <span className="truncate font-mono text-[12.5px] text-ink">{schema.name}</span>
                  <span className="shrink-0 font-mono text-[11px] text-faint">
                    {schema.fields.length} fields
                  </span>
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
            <p className="px-1 text-[12px] text-faint">No schemas in this scope.</p>
          )}
          {drafts.length ? (
            <>
              <div className="pt-2 text-[11px] uppercase tracking-[0.12em] text-faint">Drafts</div>
              {drafts.map((draft) => (
                <div key={draft.id} className="flex items-center gap-1">
                  <button
                    type="button"
                    onClick={() => props.onSelectDraft(draft.id, false)}
                    className={`${itemClass} min-w-0 flex-1`}
                  >
                    <span className="truncate font-mono text-[12.5px] text-ink">{draft.name}</span>
                    <span className="shrink-0 font-mono text-[11px] text-faint">{draft.kind}</span>
                  </button>
                  <AnnotateTargetButton
                    targetKind="draft"
                    targetId={draft.id}
                    targetName={draft.name}
                    className="shrink-0"
                  />
                </div>
              ))}
            </>
          ) : null}
        </PickerGroup>
      </div>

      {!graph.functions.length && !schemas.length && !drafts.length ? (
        <div className="mt-6">
          <InlineEmpty
            title="This folder is empty"
            detail="Add a file to start, or add a schema or draft block to inspect it here."
          />
        </div>
      ) : null}
    </div>
  );
}
