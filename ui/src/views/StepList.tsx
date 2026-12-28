import React, { useEffect, useRef, useState } from 'react';
import { ArrowRight, Check, ChevronsDown, ChevronsUp, Loader2, Route, Sparkles, X } from 'lucide-react';
import Badge from '../components/Badge';
import CodeBlock from '../components/CodeBlock';
import { useAssistantActions } from '../assistant';
import { runStepState } from '../invoke/invocation';
import type { InvocationVisual, RunStepState } from '../invoke/invocation';
import type { FnRecord, Step } from '../types/index';
import { kindMeta, stepCallee } from './helpers';
import { InlineEmpty } from './Panels';

const INITIAL_STEPS = 6;

/** Tone-to-text map keeps compact step chips legible without the Badge border. */
const TONE_TEXT: Record<string, string> = {
  ok: 'text-ok',
  warn: 'text-warn',
  info: 'text-info',
  accent: 'text-accent',
  err: 'text-err',
  neutral: 'text-muted',
};

interface StepListProps {
  fn: FnRecord;
  index: Map<string, FnRecord>;
  onCallee: (fnId: string) => void;
  run?: InvocationVisual | null;
  /** Step ids the last rescan inserted; the change ledger owns this set. */
  changedStepIds?: Set<string>;
}

/** Full execution story: six real steps first, expand on demand, real step ids. */
export function StepList({ fn, index, onCallee, run, changedStepIds }: StepListProps) {
  const [limit, setLimit] = useState(INITIAL_STEPS);
  const steps = fn.steps || [];
  const shown = steps.slice(0, limit);
  const canExpand = steps.length > shown.length;
  const canCollapse = limit > INITIAL_STEPS;

  // Keep the step currently replaying visible even when the list starts compact.
  useEffect(() => {
    if (!run || run.fnId !== fn.id || run.stepIndex < 0) return;
    if (run.stepIndex >= limit) {
      setLimit(Math.min(steps.length, run.stepIndex + 1));
    }
  }, [run, fn.id, limit, steps.length]);

  return (
    <section>
      <div className="flex items-center gap-2 border-b border-line/80 px-3 py-2">
        <Route className="h-4 w-4 text-accent" aria-hidden="true" />
        <span className="text-[14px] font-medium text-ink">Execution story</span>
        <span className="font-mono text-[12px] text-muted">
          {shown.length}/{steps.length}
        </span>
        <span className="ml-auto hidden text-[12px] text-faint sm:inline">ordered by execution</span>
      </div>
      <div className="p-3">
        {steps.length === 0 ? (
          <InlineEmpty title="No steps extracted" detail="The parser found no body facts for this function." />
        ) : (
          <ol className="relative">
            {shown.map((step, i) => (
              <StepRow
                key={step.id || i}
                step={step}
                position={i}
                index={index}
                onCallee={onCallee}
                runState={runStepState(run, fn.id, i, step.id)}
                changed={Boolean(changedStepIds?.has(step.id))}
              />
            ))}
          </ol>
        )}
        {canExpand ? (
          <button
            type="button"
            onClick={() => setLimit((current) => current + INITIAL_STEPS)}
            className="mt-2 flex w-full items-center justify-center gap-1 rounded border border-dashed border-line-strong px-2 py-1.5 text-[12px] text-muted transition-colors hover:border-line-strong hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            <ChevronsDown className="h-3 w-3" aria-hidden="true" />
            Show {steps.length - shown.length} more step{steps.length - shown.length === 1 ? '' : 's'}
          </button>
        ) : null}
        {canCollapse ? (
          <button
            type="button"
            onClick={() => setLimit(INITIAL_STEPS)}
            className="mt-2 flex w-full items-center justify-center gap-1 rounded border border-dashed border-line-strong px-2 py-1.5 text-[12px] text-muted transition-colors hover:border-line-strong hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            <ChevronsUp className="h-3 w-3" aria-hidden="true" />
            Collapse to {INITIAL_STEPS}
          </button>
        ) : null}
      </div>
    </section>
  );
}

/** One real step row: kind chip, real step id, code, inputs→output, detail, Inspect. */
function StepRow({
  step,
  position,
  index,
  onCallee,
  runState,
  changed,
}: {
  step: Step;
  position: number;
  index: Map<string, FnRecord>;
  onCallee: (fnId: string) => void;
  runState: RunStepState;
  /** True when the change ledger lists this step id as newly inserted. */
  changed: boolean;
}) {
  const meta = kindMeta(step.kind);
  const callee = stepCallee(step, index);
  const assistant = useAssistantActions();
  const unresolved = Boolean(step.callsFnId && !callee);
  const inputs = step.inputs || [];
  const rowRef = useRef<HTMLLIElement>(null);

  useEffect(() => {
    if (runState !== 'active' || !rowRef.current) return;
    const reduce = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    rowRef.current.scrollIntoView({ block: 'nearest', behavior: reduce ? 'auto' : 'smooth' });
  }, [runState]);

  return (
    <li
      ref={rowRef}
      className={`step-spine relative pb-3 pl-8 last:pb-0 ${
        changed ? 'border-l-2 border-accent bg-accent/5' : ''
      }`}
      data-step-id={step.id}
      data-run-state={runState === 'idle' ? undefined : runState}
      data-changed-step={changed ? 'true' : undefined}
      aria-current={runState === 'active' ? 'step' : undefined}
    >
      <span
        className={`step-dot absolute left-0 top-0 grid h-[22px] w-[22px] place-items-center rounded-full border font-mono text-[11px] transition-colors ${
          runState === 'active'
            ? 'border-accent bg-accent/15 text-accent'
            : runState === 'done'
              ? 'border-ok/50 bg-ok/10 text-ok'
              : runState === 'failed'
                ? 'border-err/60 bg-err/10 text-err'
                : 'border-line bg-raised text-muted'
        }`}
        title={step.id}
      >
        {runState === 'active' ? (
          <Loader2 className="h-3 w-3 animate-spin" aria-hidden="true" />
        ) : runState === 'done' ? (
          <Check className="h-3 w-3" aria-hidden="true" />
        ) : runState === 'failed' ? (
          <X className="h-3 w-3" aria-hidden="true" />
        ) : (
          position + 1
        )}
      </span>
      <div className="group">
        <div className="flex flex-wrap items-center gap-1.5">
          <Badge tone={meta.tone}>{meta.label}</Badge>
          <span className="font-mono text-[11px] text-faint" title={step.id}>
            {step.id}
          </span>
          <span className="text-[13.5px] leading-5 text-ink">{step.title}</span>
          {assistant ? (
            <button
              type="button"
              aria-label={`Ask about step ${position + 1}`}
              title={`Ask about step ${position + 1}`}
              onClick={() =>
                assistant.mention(
                  `step-${step.id || position + 1}`,
                  `Step ${position + 1}`,
                  step.title
                )
              }
              className="ml-auto grid h-6 w-6 shrink-0 place-items-center rounded border border-line text-muted opacity-0 transition-all hover:border-accent/40 hover:bg-accent/10 hover:text-accent focus-visible:opacity-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 group-hover:opacity-100"
            >
              <Sparkles className="h-3 w-3" aria-hidden="true" />
            </button>
          ) : null}
        </div>
        {step.code ? <CodeBlock code={step.code} className="mt-2" /> : null}
        {inputs.length || step.output ? (
          <div className="mt-2 flex flex-wrap items-center gap-1 font-mono text-[11.5px]">
            {inputs.length ? (
              <>
                <span className="text-faint">in</span>
                {inputs.map((input, i) => (
                  <span
                    key={`${input}-${i}`}
                    className="rounded border border-line-strong bg-raised px-1.5 py-0.5 text-muted"
                  >
                    {input}
                  </span>
                ))}
              </>
            ) : null}
            {inputs.length && step.output ? (
              <ArrowRight className="h-3 w-3 text-faint" aria-hidden="true" />
            ) : null}
            {step.output ? (
              <span className="rounded border border-accent/20 bg-accent/[0.07] px-1.5 py-0.5 text-accent/90">
                {step.output}
              </span>
            ) : null}
          </div>
        ) : null}
        {step.detail ? (
          <p className="mt-1.5 text-[12.5px] leading-4 text-muted">{step.detail}</p>
        ) : null}
        {callee ? (
          <button
            type="button"
            onClick={() => onCallee(callee.id)}
            className="mt-2 inline-flex items-center gap-1 rounded border border-accent/25 bg-accent/[0.08] px-1.5 py-1 font-mono text-[12px] text-accent transition-colors hover:bg-accent/15 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            Inspect {callee.name}()
            <ArrowRight className="h-3 w-3" aria-hidden="true" />
          </button>
        ) : null}
        {unresolved ? (
          <span className="mt-2 inline-flex items-center rounded border border-line-strong px-1.5 py-0.5 font-mono text-[11px] text-faint">
            unresolved: {step.callsFnId}
          </span>
        ) : null}
      </div>
    </li>
  );
}

/** Compact step list for Split; Inspect is plain selection, not a path move. */
export function CompactStepList({
  fn,
  index,
  onSelect,
  run,
}: {
  fn: FnRecord;
  index: Map<string, FnRecord>;
  onSelect: (fnId: string) => void;
  run?: InvocationVisual | null;
}) {
  const steps = fn.steps || [];
  if (!steps.length) {
    return <InlineEmpty title="No steps extracted" detail="Nothing to show for this function." />;
  }

  return (
    <div className="space-y-2">
      {steps.map((step, i) => {
        const meta = kindMeta(step.kind);
        const callee = stepCallee(step, index);
        const state = runStepState(run, fn.id, i, step.id);
        return (
          <div
            key={step.id || i}
            className={`flex items-start gap-2 rounded-lg border bg-surface p-2 ${
              state === 'active'
                ? 'border-accent/45 bg-accent/[0.04]'
                : state === 'failed'
                  ? 'border-err/45 bg-err/[0.04]'
                  : state === 'done'
                    ? 'border-ok/25'
                    : 'border-line'
            }`}
            data-step-id={step.id}
            data-run-state={state === 'idle' ? undefined : state}
            aria-current={state === 'active' ? 'step' : undefined}
          >
            <span
              className={`mt-0.5 grid h-5 w-5 shrink-0 place-items-center rounded-full border font-mono text-[10px] ${
                state === 'active'
                  ? 'border-accent bg-accent/15 text-accent'
                  : state === 'done'
                    ? 'border-ok/50 bg-ok/10 text-ok'
                    : state === 'failed'
                      ? 'border-err/60 bg-err/10 text-err'
                      : 'border-line bg-raised text-muted'
              }`}
              title={step.id}
            >
              {state === 'active' ? (
                <Loader2 className="h-3 w-3 animate-spin" aria-hidden="true" />
              ) : state === 'done' ? (
                <Check className="h-3 w-3" aria-hidden="true" />
              ) : state === 'failed' ? (
                <X className="h-3 w-3" aria-hidden="true" />
              ) : (
                i + 1
              )}
            </span>
            <div className="min-w-0 flex-1">
              <div className="flex flex-wrap items-center gap-1.5">
                <span className={`font-mono text-[10px] ${TONE_TEXT[meta.tone] || TONE_TEXT.neutral}`}>
                  {meta.label}
                </span>
                <span className="text-[12.5px] text-ink">{step.title}</span>
              </div>
              {step.output ? (
                <div className="mt-0.5 font-mono text-[11px] text-muted">&rarr; {step.output}</div>
              ) : null}
              {callee ? (
                <button
                  type="button"
                  onClick={() => onSelect(callee.id)}
                  className="mt-1 font-mono text-[11px] text-accent hover:text-accent/80 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                >
                  Inspect {callee.name}() &rarr;
                </button>
              ) : null}
            </div>
          </div>
        );
      })}
    </div>
  );
}
