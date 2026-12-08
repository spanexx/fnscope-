import React from 'react';
import { indexFunctions } from '../lib/graph';
import HeaderCard from './HeaderCard';
import { InputsSection, OutputsSection, TriggeredBySection } from './Panels';
import { StepList } from './StepList';
import type { CanvasViewProps } from './props';

/** Story canvas: header, real callers, inputs, steps, returns and declared errors. */
export default function StoryView({
  graph,
  fn,
  onCaller,
  onCallee,
  onInvoke,
  run,
}: CanvasViewProps) {
  if (!fn) return null;
  const index = indexFunctions(graph);

  return (
    <div className="ws-canvas-frame">
      <div className="ws-story">
        <div className="ws-story-main">
          <HeaderCard fn={fn} onInvoke={onInvoke} run={run} />
          <section className="overflow-hidden rounded-xl border border-line bg-panel">
            <StepList fn={fn} index={index} onCallee={onCallee} run={run} />
          </section>
          <section className="overflow-hidden rounded-xl border border-line bg-panel">
            <OutputsSection fn={fn} />
          </section>
        </div>

        <aside className="ws-story-rail" aria-label="Function context">
          <section className="overflow-hidden rounded-xl border border-line bg-panel">
            <TriggeredBySection fn={fn} index={index} onCaller={onCaller} />
          </section>
          <section className="overflow-hidden rounded-xl border border-line bg-panel">
            <InputsSection fn={fn} />
          </section>
        </aside>
      </div>
    </div>
  );
}
