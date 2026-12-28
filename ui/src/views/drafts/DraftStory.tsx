import React from 'react';
import {
  AlertTriangle,
  ArrowRight,
  ArrowUpRight,
  Boxes,
  CheckCircle2,
  FileCode2,
  ListTree,
  Network,
  Route,
  Sparkles,
} from 'lucide-react';
import Badge from '../../components/Badge';
import Button from '../../components/Button';
import { sortFindings, type BlueprintSeverity } from '../../blueprints/blueprintCheck';
import {
  draftFindings,
  incomingDrafts,
  inputsWithDefaults,
  resolveDraftEdgeTargets,
} from '../../drafts/draftStory';
import type { CanvasViewProps } from '../props';
import InspectSwitcher from '../InspectSwitcher';
import { InlineEmpty } from '../Panels';
import type { DraftFnRecord } from '../../types/index';
import { resolveTypeLink, type TypeLinkTarget } from '../../types/typeLinks';

/** Tone per severity, shared with the finding callouts. */
const FINDING_TONE: Record<BlueprintSeverity, 'err' | 'warn' | 'accent'> = {
  error: 'err',
  warning: 'warn',
  info: 'accent',
};

const FINDING_BORDER: Record<BlueprintSeverity, string> = {
  error: 'border-err/35 bg-err/[0.06]',
  warning: 'border-warn/35 bg-warn/[0.06]',
  info: 'border-accent/30 bg-accent/[0.05]',
};

/**
 * Full Story for an ungenerated draft: header, contract, numbered narrative,
 * connected blocks and inline findings. Every chip is a real navigation target.
 */
export default function DraftStory(props: CanvasViewProps & { draft: DraftFnRecord }) {
  const { draft, schemas, drafts, graph, blueprintFindings = [] } = props;
  const targets = resolveDraftEdgeTargets(draft, schemas, drafts);
  const callers = incomingDrafts(draft, drafts);
  const findings = sortFindings(draftFindings(blueprintFindings, draft));
  const inputs = inputsWithDefaults(draft);
  const touchedSchemas = targets.filter((target) => target.kind === 'schema');
  const calledDrafts = targets.filter((target) => target.kind === 'draft');

  const choose = (target: (typeof targets)[number]) => {
    if (target.kind === 'draft') props.onSelectDraft(target.id, false);
    else props.onSelectSchema(target.id, false);
  };
  const openType = (target: TypeLinkTarget) => {
    if (target.kind === 'schema') props.onOpenSchema(target.id);
    else props.onOpenDraft(target.id);
  };
  const returnLink = draft.returns
    ? resolveTypeLink(draft.returns, schemas, drafts)
    : null;

  return (
    <div className="ws-canvas-frame" data-draft-story={draft.id}>
      <div className="flex flex-wrap items-end justify-between gap-2">
        <div>
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-[12px] font-semibold uppercase tracking-[0.14em] text-muted">
              Story &middot; draft
            </span>
            <Badge tone="info">{draft.kind || 'draft'}</Badge>
            <Badge tone="warn" title="This block has no generated implementation yet">
              Draft &middot; Not yet generated
            </Badge>
            <InspectSwitcher {...props} />
          </div>
          <h1 className="mt-1 break-words font-mono text-[19px] leading-7 text-ink lg:text-[22px]">
            {draft.name}
          </h1>
          <div className="mt-1 flex flex-wrap items-center gap-2 text-[11.5px] text-muted">
            {draft.module ? (
              <span className="inline-flex items-center gap-1 rounded border border-line bg-panel px-1.5 py-0.5 font-mono text-[10.5px]">
                <ListTree className="h-3 w-3 text-faint" aria-hidden="true" />
                {draft.module}
              </span>
            ) : null}
            <span className="inline-flex items-center gap-1 font-mono">
              <Route className="h-3 w-3" aria-hidden="true" />
              {draft.steps.length} steps
            </span>
            <span className="inline-flex items-center gap-1 font-mono">
              <ArrowUpRight className="h-3 w-3" aria-hidden="true" />
              {draft.inputs.length} inputs
            </span>
            <span className="inline-flex items-center gap-1 font-mono">
              <Network className="h-3 w-3" aria-hidden="true" />
              {targets.length} links
            </span>
            <span className="font-mono text-faint">{draft.id}</span>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          {props.onViewChange ? (
            <>
              <Button
                size="sm"
                variant="secondary"
                onClick={() => props.onViewChange?.('split')}
                title="Open this draft in Split"
              >
                Open in Split
              </Button>
              <Button
                size="sm"
                variant="secondary"
                onClick={() => props.onViewChange?.('node')}
                title="Open this draft on the Node canvas"
              >
                Open in Node
              </Button>
            </>
          ) : null}
          {props.onGenerateCode ? (
            <Button size="sm" variant="secondary" onClick={props.onGenerateCode} data-generate-button>
              <FileCode2 className="h-3.5 w-3.5" aria-hidden="true" />
              Generate Code
            </Button>
          ) : null}
        </div>
      </div>

      {draft.description ? (
        <p className="mt-2 max-w-[860px] text-[13px] leading-5 text-muted">{draft.description}</p>
      ) : null}

      <div className="mt-3 grid gap-3 lg:grid-cols-[minmax(0,1.45fr)_minmax(0,1fr)]">
        <div className="space-y-3">
          <section className="overflow-hidden rounded-xl border border-line bg-panel">
            <div className="flex items-center gap-2 border-b border-line px-3 py-2">
              <Boxes className="h-3.5 w-3.5 text-info" aria-hidden="true" />
              <span className="text-[13px] text-ink">Overview &amp; contract</span>
              <span className="ml-auto font-mono text-[11px] text-faint">
                {inputs.length} inputs &middot; {draft.errors.length} errors
              </span>
            </div>
            <div className="space-y-3 p-3">
              <div>
                <div className="mb-1.5 flex items-center gap-2 text-[11px] uppercase tracking-[0.12em] text-muted">
                  Inputs <span className="font-mono">{inputs.length}</span>
                </div>
                {inputs.length ? (
                  <div className="overflow-hidden rounded-md border border-line">
                    <div className="grid grid-cols-[1.3fr_1fr_0.8fr_0.8fr] gap-2 border-b border-line bg-surface px-2.5 py-1 text-[10px] uppercase tracking-[0.1em] text-faint">
                      <span>Name</span>
                      <span>Type</span>
                      <span>Required</span>
                      <span>Default</span>
                    </div>
                    {inputs.map((input) => {
                      const link = resolveTypeLink(input.fieldType, schemas, drafts);
                      return (
                        <div
                          key={input.id}
                          className="grid grid-cols-[1.3fr_1fr_0.8fr_0.8fr] items-center gap-2 border-b border-line/60 px-2.5 py-1.5 last:border-b-0"
                        >
                          <span className="truncate font-mono text-[12px] text-ink">
                            {input.name}
                          </span>
                          {link ? (
                            <button
                              type="button"
                              onClick={() => openType(link)}
                              aria-label={`View ${link.kind} ${link.label} referenced by input ${input.name}`}
                              title={`View ${link.kind} ${link.label} (${input.fieldType})`}
                              className="truncate text-left font-mono text-[11.5px] text-info underline decoration-dotted underline-offset-2 hover:text-info/80 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                            >
                              {input.fieldType}
                            </button>
                          ) : (
                            <span className="truncate font-mono text-[11.5px] text-info">
                              {input.fieldType}
                            </span>
                          )}
                          <span className="font-mono text-[11px] text-muted">
                            {input.required ? 'required' : 'optional'}
                          </span>
                          <span className="truncate font-mono text-[11px] text-faint">
                            {input.default || '—'}
                          </span>
                        </div>
                      );
                    })}
                  </div>
                ) : (
                  <InlineEmpty title="No inputs" detail="This draft declares no typed inputs." />
                )}
              </div>

              <div className="grid gap-2 sm:grid-cols-2">
                <div>
                  <div className="mb-1 text-[11px] uppercase tracking-[0.12em] text-muted">
                    Return type
                  </div>
                  <div className="rounded-md border border-ok/25 bg-ok/[0.06] px-2.5 py-1.5 font-mono text-[12px] text-ok">
                    {returnLink ? (
                      <button
                        type="button"
                        onClick={() => openType(returnLink)}
                        aria-label={`View ${returnLink.kind} ${returnLink.label} returned by ${draft.name}`}
                        title={`View ${returnLink.kind} ${returnLink.label} (${draft.returns})`}
                        className="text-left underline decoration-dotted underline-offset-2 hover:text-ok/80 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                      >
                        {draft.returns || 'unspecified'}
                      </button>
                    ) : (
                      draft.returns || 'unspecified'
                    )}
                  </div>
                </div>
                <div>
                  <div className="mb-1 flex items-center gap-2 text-[11px] uppercase tracking-[0.12em] text-muted">
                    Declared errors <span className="font-mono">{draft.errors.length}</span>
                  </div>
                  {draft.errors.length ? (
                    <div className="space-y-1">
                      {draft.errors.map((error, index) => (
                        <div
                          key={`${error}-${index}`}
                          className="rounded-md border border-err/25 bg-err/[0.05] px-2.5 py-1 font-mono text-[11.5px] text-err"
                        >
                          {error}
                        </div>
                      ))}
                    </div>
                  ) : (
                    <div className="rounded-md border border-dashed border-line-strong px-2.5 py-1.5 font-mono text-[11.5px] text-faint">
                      No error paths declared
                    </div>
                  )}
                </div>
              </div>
            </div>
          </section>

          <section className="overflow-hidden rounded-xl border border-line bg-panel">
            <div className="flex items-center gap-2 border-b border-line px-3 py-2">
              <Route className="h-3.5 w-3.5 text-accent" aria-hidden="true" />
              <span className="text-[13px] text-ink">Step-by-step execution narrative</span>
              <span className="ml-auto font-mono text-[11px] text-faint">
                {draft.steps.length} steps
              </span>
            </div>
            <div className="p-3">
              {draft.steps.length ? (
                <ol className="space-y-2">
                  {draft.steps.map((step, index) => (
                    <li key={step.id || `${step.title}-${index}`} className="flex gap-2.5">
                      <div className="flex flex-col items-center">
                        <span className="grid h-6 w-6 shrink-0 place-items-center rounded-full border border-accent/40 bg-accent/10 font-mono text-[11px] text-accent">
                          {index + 1}
                        </span>
                        {index < draft.steps.length - 1 ? (
                          <span className="mt-1 w-px flex-1 bg-line" aria-hidden="true" />
                        ) : null}
                      </div>
                      <div className="min-w-0 flex-1 rounded-lg border border-line bg-surface px-2.5 py-2">
                        <div className="break-words text-[13px] text-ink">{step.title}</div>
                        {step.detail ? (
                          <p className="mt-1 text-[12px] leading-5 text-muted">{step.detail}</p>
                        ) : null}
                        {step.id ? (
                          <div className="mt-1 font-mono text-[10px] text-faint">{step.id}</div>
                        ) : null}
                      </div>
                    </li>
                  ))}
                </ol>
              ) : (
                <InlineEmpty
                  title="No steps yet"
                  detail="This draft has no narrative; open it in Split to author the contract."
                />
              )}
            </div>
          </section>

          <section className="overflow-hidden rounded-xl border border-line bg-panel">
            <div className="flex items-center gap-2 border-b border-line px-3 py-2">
              <Network className="h-3.5 w-3.5 text-accent" aria-hidden="true" />
              <span className="text-[13px] text-ink">Connected blocks</span>
              <span className="ml-auto font-mono text-[11px] text-faint">
                {calledDrafts.length} drafts &middot; {touchedSchemas.length} schemas
              </span>
            </div>
            <div className="space-y-2 p-3">
              {['draft', 'schema'].map((kind) => {
                const group = targets.filter((target) => target.kind === kind);
                if (!group.length) return null;
                return (
                  <div key={kind}>
                    <div className="mb-1 text-[10.5px] uppercase tracking-[0.12em] text-faint">
                      {kind === 'draft' ? 'Calls and drafts' : 'Schema blocks'}
                    </div>
                    <div className="flex flex-wrap gap-1.5">
                      {group.map((target) => (
                        <button
                          key={target.key}
                          type="button"
                          onClick={() => choose(target)}
                          data-draft-target={target.id}
                          className="inline-flex min-w-0 items-center gap-1.5 rounded-md border border-line bg-surface px-2 py-1 text-left transition-colors hover:border-accent/40 hover:bg-accent/[0.06] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                        >
                          <ArrowRight className="h-3 w-3 shrink-0 text-accent" aria-hidden="true" />
                          <span className="truncate font-mono text-[12px] text-ink">
                            {target.name}
                          </span>
                          {target.kinds.map((kindName) => (
                            <Badge key={kindName} tone={kind === 'schema' ? 'info' : 'accent'}>
                              {kindName}
                            </Badge>
                          ))}
                          {target.labels.length ? (
                            <span className="truncate font-mono text-[10.5px] text-faint">
                              {target.labels.join(', ')}
                            </span>
                          ) : null}
                        </button>
                      ))}
                    </div>
                  </div>
                );
              })}
              {!targets.length ? (
                <InlineEmpty
                  title="No connected blocks"
                  detail="Drag from the draft's out port on the Node canvas to wire a schema or draft."
                />
              ) : null}
            </div>
          </section>
        </div>

        <aside className="space-y-3">
          <section className="rounded-xl border border-line bg-panel p-3">
            <div className="mb-2 flex items-center gap-2">
              <Sparkles className="h-3.5 w-3.5 text-accent" aria-hidden="true" />
              <span className="text-[13px] text-ink">Generation status</span>
            </div>
            <div className="space-y-1.5 text-[12.5px] leading-5 text-muted">
              <p>
                This is an authored Blueprint block. No function exists in the scanned graph until the
                codegen loop writes one.
              </p>
              <div className="flex flex-wrap gap-1">
                <Badge tone="warn">not generated</Badge>
                <Badge tone="neutral">{graph.functions.length} scanned functions</Badge>
              </div>
            </div>
            {props.onGenerateCode ? (
              <div className="mt-2">
                <Button size="sm" variant="secondary" onClick={props.onGenerateCode}>
                  <FileCode2 className="h-3.5 w-3.5" aria-hidden="true" />
                  Plan generation
                </Button>
              </div>
            ) : null}
          </section>

          <section className="rounded-xl border border-line bg-panel p-3">
            <div className="mb-2 flex items-center gap-2">
              <ArrowUpRight className="h-3.5 w-3.5 text-info" aria-hidden="true" />
              <span className="text-[13px] text-ink">Incoming draft calls</span>
              <span className="ml-auto font-mono text-[11px] text-faint">{callers.length}</span>
            </div>
            {callers.length ? (
              <div className="space-y-1">
                {callers.map((caller) => (
                  <button
                    key={caller.key}
                    type="button"
                    onClick={() => props.onSelectDraft(caller.id, false)}
                    className="flex w-full items-center justify-between gap-2 rounded-md border border-line bg-surface px-2 py-1.5 text-left transition-colors hover:border-accent/40 hover:bg-accent/[0.06] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                  >
                    <span className="truncate font-mono text-[12px] text-ink">{caller.name}</span>
                    <span className="flex shrink-0 gap-1">
                      {caller.kinds.map((kindName) => (
                        <Badge key={kindName} tone="accent">
                          {kindName}
                        </Badge>
                      ))}
                    </span>
                  </button>
                ))}
              </div>
            ) : (
              <p className="text-[12px] leading-5 text-faint">
                No authored draft calls this block yet. It reads as an entry point.
              </p>
            )}
          </section>

          <section className="rounded-xl border border-line bg-panel p-3">
            <div className="mb-2 flex items-center gap-2">
              {findings.length ? (
                <AlertTriangle className="h-3.5 w-3.5 text-warn" aria-hidden="true" />
              ) : (
                <CheckCircle2 className="h-3.5 w-3.5 text-ok" aria-hidden="true" />
              )}
              <span className="text-[13px] text-ink">Inline audit findings</span>
              <span className="ml-auto font-mono text-[11px] text-faint">{findings.length}</span>
            </div>
            {findings.length ? (
              <div className="space-y-1.5">
                {findings.map((finding) => (
                  <div
                    key={finding.id}
                    data-draft-finding={finding.id}
                    className={`rounded-md border px-2.5 py-1.5 ${FINDING_BORDER[finding.severity]}`}
                  >
                    <div className="flex items-center gap-2">
                      <Badge tone={FINDING_TONE[finding.severity]}>{finding.severity}</Badge>
                      <span className="font-mono text-[10.5px] text-faint">{finding.rule}</span>
                    </div>
                    <p className="mt-1 text-[12px] leading-5 text-ink">{finding.message}</p>
                    {finding.patch ? (
                      <p className="mt-1 font-mono text-[10.5px] text-accent">
                        A deterministic fix is available in the Blueprint panel.
                      </p>
                    ) : null}
                  </div>
                ))}
              </div>
            ) : (
              <p className="text-[12px] leading-5 text-muted">
                No audit finding targets this draft. Run Inspect Blueprint to refresh the whole
                project audit.
              </p>
            )}
          </section>
        </aside>
      </div>
    </div>
  );
}
