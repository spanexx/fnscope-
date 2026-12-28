import React from 'react';
import { ArrowDownLeft, ArrowRight, ArrowUpRight, Crosshair } from 'lucide-react';
import Badge from '../components/Badge';
import { AnnotateTargetButton } from '../annotations/AnnotationsContext';
import { indexFunctions, isEntryPointCandidate, languageForPath } from '../graph/graph';
import { resolveSelection } from '../state/selection';
import type { CallerRef, FnRecord, Step } from '../types/index';
import { callerTarget, moduleLabel, signature } from './helpers';
import InspectSwitcher from './InspectSwitcher';
import { SchemaMapPane, ScopeMapPicker } from './MapSelection';
import DraftMapPane from './drafts/DraftMap';
import RunStatus from './RunStatus';
import { SchemasTouched } from './SchemaLinkList';
import type { CanvasViewProps } from './props';

/** 1-Hop canvas: function callers/callees, schema relations/drafts, or a scope picker. */
export default function MapView(props: CanvasViewProps) {
  const { graph, fn, highlight, onCaller, onCallee, trail, run } = props;
  const resolved = resolveSelection(
    { fn, schemas: props.schemas, drafts: props.drafts },
    props.selection
  );
  if (resolved.kind === 'schema' && resolved.schema) {
    return <SchemaMapPane {...props} schema={resolved.schema} />;
  }
  if (resolved.kind === 'draft' && resolved.draft) {
    return <DraftMapPane {...props} draft={resolved.draft} />;
  }
  if (resolved.kind === 'scope') return <ScopeMapPicker {...props} />;
  if (!fn) return null;
  const index = indexFunctions(graph);
  const language = languageForPath(fn.filePath);
  const callers = fn.calledBy || [];
  const activeStep =
    run && run.fnId === fn.id && run.phase === 'revealing'
      ? (fn.steps || [])[run.stepIndex]
      : null;
  const runPhase = run && run.fnId === fn.id ? run.phase : null;
  const runClass =
    runPhase === 'running' || runPhase === 'revealing'
      ? 'run-active'
      : runPhase === 'done'
        ? 'run-done'
        : runPhase === 'failed'
          ? 'run-failed'
          : '';

  // One callee per distinct real callsFnId, preserving first appearance order.
  const calleeMap = new Map<string, Step>();
  for (const step of fn.steps || []) {
    if (step.callsFnId && !calleeMap.has(step.callsFnId)) calleeMap.set(step.callsFnId, step);
  }
  const callees = [...calleeMap.entries()];
  const highlightedNodes = new Set(highlight?.nodeIds ?? []);

  return (
    <div className="ws-canvas-frame">
      <div className="flex flex-wrap items-end justify-between gap-2">
        <div>
          <div className="flex items-center gap-2">
            <span className="text-[12px] font-semibold uppercase tracking-[0.14em] text-muted">
              1-Hop call neighborhood
            </span>
            <Badge tone="neutral">{language}</Badge>
            <InspectSwitcher {...props} />
            <RunStatus run={run} fn={fn} />
          </div>
          <div className="mt-1 font-mono text-[18px] text-ink">{fn.name}()</div>
          {trail && trail.length ? (
            <p
              className="mt-1 truncate font-mono text-[11.5px] text-faint"
              title={trail.map((crumb) => crumb.label).join(' \u203a ')}
            >
              Path: {trail.map((crumb) => crumb.label).join(' \u203a ')}
            </p>
          ) : null}
        </div>
        <p className="max-w-[420px] text-[12.5px] leading-4 text-muted">
          Click a caller to prepend it to the call path, or a callee to append it. The current
          function stays in the centre.
        </p>
      </div>

      <div className="mt-4 grid items-start gap-3 lg:grid-cols-[1fr_1.25fr_1fr]">
        <div>
          <div className="mb-2 flex items-center gap-1.5 text-[12px] uppercase tracking-[0.12em] text-muted">
            <ArrowDownLeft className="h-3 w-3 text-info" aria-hidden="true" />
            Callers <span className="font-mono">{callers.length}</span>
          </div>
          <div className="space-y-2">
            {callers.length ? (
              callers.map((caller, i) => (
                <MapCallerCard
                  key={`${caller.fnId || caller.name}-${i}`}
                  caller={caller}
                  index={index}
                  onCaller={onCaller}
                  highlighted={Boolean(caller.fnId && highlightedNodes.has(caller.fnId))}
                />
              ))
            ) : (
              <MapEmpty label="No callers" />
            )}
          </div>
        </div>

        <div>
          <div className="mb-2 flex items-center gap-1.5 text-[12px] uppercase tracking-[0.12em] text-accent">
            <Crosshair className="h-3 w-3" aria-hidden="true" />
            Current function
          </div>
          <div
            className={`rounded-xl border border-accent/40 bg-accent/[0.06] p-4 ${runClass} ${
              highlightedNodes.has(fn.id) ? 'ring-2 ring-warn' : ''
            }`}
            data-run-phase={runPhase ?? undefined}
            data-highlighted={highlightedNodes.has(fn.id) ? 'true' : undefined}
          >
            <div className="flex flex-wrap gap-1">
              <Badge tone="neutral" title={fn.module}>
                {moduleLabel(fn.module)}
              </Badge>
              <Badge tone={fn.purity === 'pure' ? 'ok' : 'warn'}>
                {fn.purity === 'pure' ? 'pure' : 'side-effect'}
              </Badge>
              {isEntryPointCandidate(fn) ? <Badge tone="accent">entry point</Badge> : null}
            </div>
            <div className="mt-2 flex flex-wrap items-center justify-between gap-2">
              <span className="break-words font-mono text-[16px] leading-6 text-ink">
                {signature(fn)}
              </span>
              <AnnotateTargetButton
                targetKind="function"
                targetId={fn.id}
                targetName={fn.name}
                showLabel
              />
            </div>
            <p className="mt-2 text-[13px] leading-5 text-muted">
              {fn.description || 'No description in the manifest.'}
            </p>
            <div className="mt-3 font-mono text-[11.5px] text-muted">
              {fn.filePath}:{fn.line}
            </div>
          </div>
          <div className="mt-2 rounded-lg border border-dashed border-line-strong px-3 py-2 text-[12px] leading-4 text-muted">
            <span className="text-muted">Story tip:</span> the breadcrumb records the path you take;
            use <span className="font-mono text-muted">&larr;</span> to step back.
          </div>
          <div className="mt-2 rounded-lg border border-line bg-panel p-2.5">
            <SchemasTouched
              links={props.schemaLinks}
              fnId={fn.id}
              schemas={props.schemas}
              onSelect={props.onSelectSchema}
            />
          </div>
        </div>

        <div>
          <div className="mb-2 flex items-center gap-1.5 text-[12px] uppercase tracking-[0.12em] text-muted">
            <ArrowUpRight className="h-3 w-3 text-ok" aria-hidden="true" />
            Callees <span className="font-mono">{callees.length}</span>
          </div>
          <div className="space-y-2">
            {callees.length ? (
              callees.map(([id, step]) => (
                <MapCalleeCard
                  key={id}
                  id={id}
                  step={step}
                  index={index}
                  onCallee={onCallee}
                  active={activeStep?.callsFnId === id}
                  highlighted={highlightedNodes.has(id)}
                />
              ))
            ) : (
              <MapEmpty label="No resolved callees" />
            )}
          </div>
        </div>
      </div>
    </div>
  );
}

/** A real caller card; Jump is offered only when the target resolves in-scope. */
function MapCallerCard({
  caller,
  index,
  onCaller,
  highlighted = false,
}: {
  caller: CallerRef;
  index: Map<string, FnRecord>;
  onCaller: (fnId: string) => void;
  highlighted?: boolean;
}) {
  const target = callerTarget(caller, index);
  return (
    <div
      className={`rounded-lg border border-line bg-panel p-2.5 ${
        highlighted ? 'ring-2 ring-warn' : ''
      }`}
      data-highlighted={highlighted ? 'true' : undefined}
    >
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0">
          <div className="truncate font-mono text-[13px] text-ink">{caller.name}()</div>
          <div className="mt-0.5 truncate font-mono text-[11px] text-muted">{caller.module}</div>
        </div>
        <div className="flex shrink-0 items-center gap-1">
          {target ? (
            <AnnotateTargetButton
              targetKind="function"
              targetId={target.id}
              targetName={target.name}
            />
          ) : null}
          {target ? (
            <button
              type="button"
              onClick={() => onCaller(target.id)}
              className="inline-flex shrink-0 items-center gap-1 rounded border border-info/25 bg-info/10 px-1.5 py-0.5 font-mono text-[11px] text-info transition-colors hover:bg-info/20 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
            >
              Jump
              <ArrowDownLeft className="h-2.5 w-2.5" aria-hidden="true" />
            </button>
          ) : (
            <span className="shrink-0 rounded border border-line-strong px-1.5 py-0.5 font-mono text-[10px] text-faint">
              {caller.fnId ? 'outside scope' : 'external'}
            </span>
          )}
        </div>
      </div>
    </div>
  );
}

/** A real callee card; unresolved callees stay visible but marked out of scope. */
function MapCalleeCard({
  id,
  step,
  index,
  onCallee,
  active = false,
  highlighted = false,
}: {
  id: string;
  step: Step;
  index: Map<string, FnRecord>;
  onCallee: (fnId: string) => void;
  active?: boolean;
  highlighted?: boolean;
}) {
  const target = index.get(id);
  if (!target) {
    return (
      <div className="rounded-lg border border-dashed border-line-strong bg-surface p-2.5 opacity-70">
        <div className="truncate font-mono text-[13px] text-muted">{id}</div>
        <div className="mt-0.5 text-[11px] text-faint">outside this scope</div>
      </div>
    );
  }
  return (
    <div
      data-run-active={active || undefined}
      data-highlighted={highlighted ? 'true' : undefined}
      className={`relative rounded-lg border bg-panel p-2.5 transition-colors ${
        active
          ? 'run-callee-active border-accent/50 bg-accent/[0.06]'
          : 'border-line hover:border-ok/30 hover:bg-ok/[0.04]'
      } ${highlighted ? 'ring-2 ring-warn' : ''}`}
    >
      <button
        type="button"
        onClick={() => onCallee(target.id)}
        className="flex w-full items-center justify-between gap-2 pr-7 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
      >
        <span className="truncate font-mono text-[13px] text-ink">{target.name}()</span>
        <ArrowRight className={`h-3 w-3 shrink-0 ${active ? 'text-accent' : 'text-ok/70'}`} aria-hidden="true" />
      </button>
      <div className="mt-0.5 truncate pr-7 text-[11px] text-muted">{step.title}</div>
      <AnnotateTargetButton
        targetKind="function"
        targetId={target.id}
        targetName={target.name}
        className="absolute right-1 top-1.5 h-5 px-1"
      />
    </div>
  );
}

/** Honest dashed placeholder for an empty side of the neighbourhood. */
function MapEmpty({ label }: { label: string }) {
  return (
    <div className="rounded-lg border border-dashed border-line-strong px-3 py-6 text-center text-[12px] text-faint">
      {label}
    </div>
  );
}
