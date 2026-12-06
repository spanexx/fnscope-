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
    <div className="mx-auto w-full max-w-[1020px] px-4 py-4 sm:px-5">
      <HeaderCard fn={fn} onInvoke={onInvoke} run={run} />
      <div className="mt-3 divide-y divide-line rounded-xl border border-line bg-panel">
        <TriggeredBySection fn={fn} index={index} onCaller={onCaller} />
        <InputsSection fn={fn} />
        <StepList fn={fn} index={index} onCallee={onCallee} run={run} />
        <OutputsSection fn={fn} />
      </div>
    </div>
  );
}
