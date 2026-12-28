import React from 'react';
import { ArrowDownLeft, ArrowRight, ArrowUpRight, Crosshair } from 'lucide-react';
import Badge from '../../components/Badge';
import {
  incomingDrafts,
  inputsWithDefaults,
  resolveDraftEdgeTargets,
} from '../../drafts/draftStory';
import type { DraftFnRecord } from '../../types/index';
import InspectSwitcher from '../InspectSwitcher';
import type { CanvasViewProps } from '../props';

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

function TargetButton({
  name,
  kinds,
  onClick,
  tone,
}: {
  name: string;
  kinds: string[];
  onClick: () => void;
  tone: 'draft' | 'schema';
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="flex w-full items-center justify-between gap-2 rounded-lg border border-line bg-panel p-2.5 text-left transition-colors hover:border-accent/40 hover:bg-accent/[0.05] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
    >
      <span className="truncate font-mono text-[13px] text-ink">{name}</span>
      <span className="flex shrink-0 flex-wrap justify-end gap-1">
        {kinds.length ? (
          kinds.map((kind) => (
            <Badge key={kind} tone={tone === 'schema' ? 'info' : 'accent'}>
              {kind}
            </Badge>
          ))
        ) : (
          <Badge tone="neutral">{tone}</Badge>
        )}
      </span>
    </button>
  );
}

/**
 * 1-Hop for an ungenerated draft: incoming caller drafts and inputs on the left,
 * the draft itself in the centre, outgoing draft/schema links on the right.
 */
export default function DraftMapPane(props: CanvasViewProps & { draft: DraftFnRecord }) {
  const { draft, schemas, drafts } = props;
  const callers = incomingDrafts(draft, drafts);
  const targets = resolveDraftEdgeTargets(draft, schemas, drafts);
  const inputs = inputsWithDefaults(draft);
  const outgoingDrafts = targets.filter((target) => target.kind === 'draft');
  const outgoingSchemas = targets.filter((target) => target.kind === 'schema');

  return (
    <div className="ws-canvas-frame" data-draft-map={draft.id}>
      <div className="flex flex-wrap items-end justify-between gap-2">
        <div>
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-[12px] font-semibold uppercase tracking-[0.14em] text-muted">
              1-Hop &middot; draft
            </span>
            <Badge tone="info">{draft.kind || 'draft'}</Badge>
            <Badge tone="warn">Draft &middot; Not yet generated</Badge>
            <InspectSwitcher {...props} />
          </div>
          <div className="mt-1 font-mono text-[18px] text-ink">{draft.name}</div>
        </div>
        <p className="max-w-[420px] text-[12.5px] leading-4 text-muted">
          Authored callers and inputs sit on the left; outgoing draft calls and schema wires on the
          right. Every chip moves the selection.
        </p>
      </div>

      <div className="mt-4 grid items-start gap-3 lg:grid-cols-[1fr_1.25fr_1fr]">
        <div>
          <SideHeading
            icon={<ArrowDownLeft className="h-3 w-3 text-info" aria-hidden="true" />}
            label="Incoming"
            count={callers.length + inputs.length}
            tone="text-muted"
          />
          <div className="space-y-2">
            {callers.length ? (
              callers.map((caller) => (
                <TargetButton
                  key={caller.key}
                  name={caller.name}
                  kinds={caller.kinds}
                  tone="draft"
                  onClick={() => props.onSelectDraft(caller.id, false)}
                />
              ))
            ) : (
              <div className="rounded-lg border border-dashed border-line-strong px-3 py-3 text-center text-[12px] text-faint">
                No authored draft calls this block
              </div>
            )}
            <div className="pt-1 text-[10.5px] uppercase tracking-[0.12em] text-faint">
              Inputs <span className="font-mono">{inputs.length}</span>
            </div>
            {inputs.length ? (
              inputs.map((input) => (
                <div
                  key={input.id}
                  className="flex items-center justify-between gap-2 rounded-lg border border-line bg-panel p-2"
                >
                  <span className="truncate font-mono text-[12px] text-ink">{input.name}</span>
                  <span className="flex shrink-0 items-center gap-1">
                    <Badge tone="info">{input.fieldType}</Badge>
                    {input.required ? <Badge tone="warn">required</Badge> : null}
                  </span>
                </div>
              ))
            ) : (
              <div className="rounded-lg border border-dashed border-line-strong px-3 py-2 text-center text-[12px] text-faint">
                No typed inputs
              </div>
            )}
          </div>
        </div>

        <div>
          <div className="mb-2 flex items-center gap-1.5 text-[12px] uppercase tracking-[0.12em] text-accent">
            <Crosshair className="h-3 w-3" aria-hidden="true" />
            Current draft
          </div>
          <div className="rounded-xl border border-accent/40 bg-accent/[0.06] p-4">
            <div className="flex flex-wrap gap-1">
              <Badge tone="info">{draft.kind || 'draft'}</Badge>
              <Badge tone="neutral">{draft.module || 'no module'}</Badge>
              <Badge tone="warn">not generated</Badge>
            </div>
            <div className="mt-2 break-words font-mono text-[16px] leading-6 text-ink">
              {draft.name}
            </div>
            <p className="mt-2 text-[13px] leading-5 text-muted">
              {draft.description || 'No description in the draft record.'}
            </p>
            <div className="mt-3 flex flex-wrap gap-2 font-mono text-[11.5px] text-muted">
              <span>{draft.steps.length} steps</span>
              <span aria-hidden="true">&middot;</span>
              <span>{draft.inputs.length} inputs</span>
              <span aria-hidden="true">&middot;</span>
              <span>{draft.edges.length} edges</span>
            </div>
            <div className="mt-2 rounded border border-ok/20 bg-ok/[0.06] px-2 py-1 font-mono text-[11.5px] text-ok">
              returns {draft.returns || 'unspecified'}
            </div>
          </div>
          <div className="mt-2 rounded-lg border border-dashed border-line-strong px-3 py-2 text-[12px] leading-4 text-muted">
            <span className="text-muted">Story tip:</span> open the draft in Story or Split to read
            the full contract and numbered narrative.
          </div>
        </div>

        <div>
          <SideHeading
            icon={<ArrowUpRight className="h-3 w-3 text-ok" aria-hidden="true" />}
            label="Outgoing"
            count={outgoingDrafts.length + outgoingSchemas.length}
            tone="text-muted"
          />
          <div className="space-y-2">
            {outgoingDrafts.length ? (
              outgoingDrafts.map((target) => (
                <TargetButton
                  key={target.key}
                  name={target.name}
                  kinds={target.kinds}
                  tone="draft"
                  onClick={() => props.onSelectDraft(target.id, false)}
                />
              ))
            ) : null}
            {outgoingSchemas.length ? (
              outgoingSchemas.map((target) => (
                <TargetButton
                  key={target.key}
                  name={target.name}
                  kinds={target.kinds}
                  tone="schema"
                  onClick={() => props.onSelectSchema(target.id, false)}
                />
              ))
            ) : null}
            {!targets.length ? (
              <div className="rounded-lg border border-dashed border-line-strong px-3 py-6 text-center text-[12px] text-faint">
                No outgoing draft or schema link
              </div>
            ) : null}
          </div>
        </div>
      </div>

      {draft.errors.length ? (
        <div className="mt-3 rounded-xl border border-line bg-panel p-3">
          <div className="mb-1.5 flex items-center gap-2 text-[11px] uppercase tracking-[0.12em] text-muted">
            Declared errors <span className="font-mono">{draft.errors.length}</span>
          </div>
          <div className="flex flex-wrap gap-1.5">
            {draft.errors.map((error, index) => (
              <span
                key={`${error}-${index}`}
                className="rounded border border-err/25 bg-err/[0.05] px-2 py-0.5 font-mono text-[11px] text-err"
              >
                {error}
              </span>
            ))}
          </div>
        </div>
      ) : null}

      {props.onViewChange ? (
        <div className="mt-3 flex flex-wrap gap-1.5">
          <button
            type="button"
            onClick={() => props.onViewChange?.('story')}
            className="inline-flex items-center gap-1 rounded border border-line bg-panel px-2 py-1 font-mono text-[11px] text-muted transition-colors hover:border-accent/40 hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            Open Story
            <ArrowRight className="h-3 w-3" aria-hidden="true" />
          </button>
        </div>
      ) : null}
    </div>
  );
}
