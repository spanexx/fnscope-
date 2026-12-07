import React, { useId, useMemo, useState } from 'react';
import Badge from '../components/Badge';
import {
  buildNodeView,
  NODE_DEPTH,
  NODE_LIMIT,
  type NodeDirection,
} from '../lib/nodeView';
import type { FnRecord } from '../lib/types';
import RunStatus from './RunStatus';
import type { CanvasViewProps } from './props';

const CARD_W = 280;
const CARD_H = 156;
const COL_GAP = 76;
const ROW_GAP = 20;
const PAD = 22;

interface NodeCardProps {
  fn: FnRecord;
  selected: boolean;
  active: boolean;
  activeStepId: string | null;
  onSelect: (fnId: string) => void;
}

/** One sharp rectangular function block with its fnId, inputs and steps. */
function NodeCard({ fn, selected, active, activeStepId, onSelect }: NodeCardProps) {
  const activeStep = activeStepId
    ? (fn.steps || []).find((step) => step.id === activeStepId) ?? null
    : null;
  const activeInputs = new Set(activeStep?.inputIds ?? []);
  const parameters = fn.parameters || [];

  return (
    <button
      type="button"
      onClick={() => onSelect(fn.id)}
      data-node-fn={fn.id}
      title={`Select ${fn.name}`}
      className={`absolute overflow-hidden rounded-none border-2 bg-surface p-2.5 text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
        selected ? 'border-accent' : 'border-line-strong hover:border-muted'
      } ${active ? 'ring-2 ring-accent/30' : ''}`}
      style={{ left: 0, top: 0, width: CARD_W, height: CARD_H }}
    >
      <div className="flex items-start justify-between gap-2">
        <span className="truncate font-mono text-[13px] font-semibold text-ink" title={fn.name}>
          {fn.name}()
        </span>
        <span className="shrink-0 border border-line px-1 py-0.5 font-mono text-[9px] uppercase tracking-[0.1em] text-faint">
          fn
        </span>
      </div>
      <div className="mt-0.5 truncate font-mono text-[9.5px] text-faint" title={fn.id}>
        {fn.id}
      </div>

      <div className="mt-2 flex min-h-[18px] flex-wrap gap-1">
        {parameters.length ? (
          parameters.slice(0, 4).map((parameter, index) => {
            const inputId = parameter.inputId || `${fn.id}:input:${parameter.name}:${index}`;
            const highlighted = activeInputs.has(inputId);
            return (
              <span
                key={inputId}
                title={inputId}
                data-input-id={inputId}
                className={`border px-1 py-0.5 font-mono text-[9.5px] ${
                  highlighted
                    ? 'border-accent bg-accent/10 text-accent'
                    : 'border-line text-muted'
                }`}
              >
                {parameter.name}
              </span>
            );
          })
        ) : (
          <span className="text-[10px] text-faint">no inputs</span>
        )}
        {parameters.length > 4 ? (
          <span className="px-1 py-0.5 font-mono text-[9.5px] text-faint">
            +{parameters.length - 4}
          </span>
        ) : null}
      </div>

      <div className="mt-2 space-y-0.5">
        {(fn.steps || []).slice(0, 3).map((step) => (
          <div
            key={step.id}
            className={`flex items-baseline gap-1 font-mono text-[9.5px] ${
              step.id === activeStepId ? 'text-accent' : 'text-muted'
            }`}
            data-step-id={step.id}
          >
            <span className="shrink-0 text-faint">{step.id}</span>
            <span className="truncate">{step.title}</span>
          </div>
        ))}
        {(fn.steps || []).length > 3 ? (
          <div className="font-mono text-[9px] text-faint">
            +{(fn.steps || []).length - 3} steps
          </div>
        ) : null}
        {!(fn.steps || []).length ? (
          <div className="font-mono text-[9px] text-faint">no steps</div>
        ) : null}
      </div>
    </button>
  );
}

/** Node canvas: anchored reachability as sharp blocks and directed edges. */
export default function NodeView({ graph, fn, run, onSelect }: CanvasViewProps) {
  const [direction, setDirection] = useState<NodeDirection>('forward');
  const markerId = useId().replace(/:/g, '');
  const view = useMemo(
    () => buildNodeView(graph, fn?.id ?? '', direction),
    [graph, fn?.id, direction]
  );
  if (!fn) return null;

  const maxDepth = view.layers.length ? view.layers[view.layers.length - 1].depth : 0;
  const maxRows = Math.max(1, ...view.layers.map((layer) => layer.nodes.length));
  const positions = new Map<string, { x: number; y: number }>();
  for (const layer of view.layers) {
    const column = direction === 'forward' ? layer.depth : maxDepth - layer.depth;
    const offset = ((maxRows - layer.nodes.length) * (CARD_H + ROW_GAP)) / 2;
    layer.nodes.forEach((node, index) => {
      positions.set(node.id, {
        x: PAD + column * (CARD_W + COL_GAP),
        y: PAD + offset + index * (CARD_H + ROW_GAP),
      });
    });
  }
  const width = PAD * 2 + (maxDepth + 1) * CARD_W + maxDepth * COL_GAP;
  const height = PAD * 2 + maxRows * CARD_H + (maxRows - 1) * ROW_GAP;

  const activeStepId =
    run && run.fnId === fn.id && run.phase === 'revealing'
      ? run.stepIds[run.stepIndex] ?? null
      : null;
  const activeStep = activeStepId
    ? (fn.steps || []).find((step) => step.id === activeStepId) ?? null
    : null;
  const activeEdgeKey = activeStep ? `${fn.id}:${activeStep.id}` : null;

  return (
    <div className="mx-auto w-full max-w-[1240px] px-5 py-5 sm:px-7">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div>
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-[12px] font-semibold uppercase tracking-[0.14em] text-muted">
              Node view
            </span>
            <Badge tone="neutral">{direction === 'forward' ? 'Downstream' : 'Callers'}</Badge>
            <RunStatus run={run} fn={fn} />
          </div>
          <div className="mt-1 font-mono text-[18px] text-ink">{fn.name}()</div>
          <p className="mt-1 font-mono text-[11.5px] text-faint">
            Anchored on {fn.id} · {view.nodes.length} blocks · {view.edges.length} edges · depth{' '}
            {NODE_DEPTH} · max {NODE_LIMIT}
          </p>
        </div>

        <div className="flex items-center gap-2">
          <span className="text-[10.5px] uppercase tracking-[0.12em] text-faint">Direction</span>
          <div
            role="group"
            aria-label="Reachability direction"
            className="inline-flex rounded-none border border-line-strong bg-bg p-0.5"
          >
            <button
              type="button"
              aria-pressed={direction === 'forward'}
              onClick={() => setDirection('forward')}
              className={`rounded-none px-2.5 py-1 text-[11.5px] transition-colors ${
                direction === 'forward' ? 'bg-active text-ink' : 'text-muted hover:text-ink'
              }`}
            >
              Downstream
            </button>
            <button
              type="button"
              aria-pressed={direction === 'backward'}
              onClick={() => setDirection('backward')}
              className={`rounded-none px-2.5 py-1 text-[11.5px] transition-colors ${
                direction === 'backward' ? 'bg-active text-ink' : 'text-muted hover:text-ink'
              }`}
            >
              Callers
            </button>
          </div>
        </div>
      </div>

      {view.truncated ? (
        <p className="mt-2 border border-warn/35 bg-warn/10 px-2 py-1 text-[11.5px] text-warn">
          Showing the first {NODE_LIMIT} reachable functions or {NODE_DEPTH} hops. Narrow the
          selection to see the rest.
        </p>
      ) : null}

      <div className="mt-3 overflow-auto border border-line bg-bg" style={{ maxHeight: '70vh' }}>
        <div className="relative" style={{ width, height }}>
          <svg
            className="pointer-events-none absolute inset-0"
            width={width}
            height={height}
            aria-hidden="true"
          >
            <defs>
              <marker
                id={markerId}
                viewBox="0 0 8 8"
                refX="7"
                refY="4"
                markerWidth="7"
                markerHeight="7"
                orient="auto-start-reverse"
              >
                <path d="M 0 0 L 8 4 L 0 8 z" fill="context-stroke" />
              </marker>
            </defs>
            {view.edges.map((edge) => {
              const from = positions.get(edge.from);
              const to = positions.get(edge.to);
              if (!from || !to) return null;
              const x1 = from.x + CARD_W;
              const y1 = from.y + CARD_H / 2;
              const x2 = to.x;
              const y2 = to.y + CARD_H / 2;
              const active = activeEdgeKey === `${edge.fnId}:${edge.stepId}`;
              const path = `M ${x1} ${y1} C ${x1 + 46} ${y1}, ${x2 - 46} ${y2}, ${x2} ${y2}`;
              return (
                <g
                  key={`${edge.from}\u0000${edge.to}\u0000${edge.stepId}`}
                  className={active ? 'text-accent' : 'text-line-strong'}
                >
                  <path
                    d={path}
                    fill="none"
                    stroke="currentColor"
                    strokeWidth={active ? 2.5 : 1.4}
                    markerEnd={`url(#${markerId})`}
                  />
                  <text
                    x={(x1 + x2) / 2}
                    y={(y1 + y2) / 2 - 5}
                    textAnchor="middle"
                    fill="currentColor"
                    fontSize="9"
                    fontFamily="var(--font-mono)"
                    opacity={active ? 1 : 0.65}
                  >
                    {edge.stepId}
                  </text>
                </g>
              );
            })}
          </svg>

          {view.nodes.map((node) => {
            const position = positions.get(node.id);
            if (!position) return null;
            return (
              <div
                key={node.id}
                className="absolute"
                style={{ left: position.x, top: position.y }}
              >
                <NodeCard
                  fn={node}
                  selected={node.id === fn.id}
                  active={Boolean(
                    run &&
                      run.fnId === node.id &&
                      (run.phase === 'running' || run.phase === 'revealing')
                  )}
                  activeStepId={run && run.fnId === node.id ? activeStepId : null}
                  onSelect={onSelect}
                />
              </div>
            );
          })}
        </div>
      </div>

      {view.nodes.length <= 1 ? (
        <p className="mt-2 text-[12px] text-muted">
          {direction === 'forward'
            ? 'No resolved downstream calls in this scan.'
            : 'No resolved callers in this scan.'}
        </p>
      ) : null}
    </div>
  );
}
