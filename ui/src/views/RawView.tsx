import React from 'react';
import JsonBlock from '../invoke/JsonBlock';
import RunStatus from './RunStatus';
import type { CanvasViewProps } from './props';

/** Raw canvas: the complete, untrimmed FnRecord in the shared flashcard preview. */
export default function RawView({ fn, run }: CanvasViewProps) {
  if (!fn) return null;
  const json = JSON.stringify(fn, null, 2);

  return (
    <div className="mx-auto w-full max-w-[1000px] px-5 py-5 sm:px-7">
      <div className="flex flex-wrap items-end justify-between gap-2">
        <div>
          <span className="text-[12px] font-semibold uppercase tracking-[0.14em] text-muted">
            Raw manifest record
          </span>
          <div className="mt-1 flex flex-wrap items-center gap-2 font-mono text-[18px] text-ink">
            {fn.name}()
            <RunStatus run={run} fn={fn} />
          </div>
        </div>
        <span className="font-mono text-[11.5px] text-muted">{fn.id}</span>
      </div>

      <div className="mt-3">
        <JsonBlock
          label={`${fn.id}.json`}
          text={json}
          rootLabel="record"
          maxPreviewHeight={560}
          hint="Complete record from the served manifest; Copy JSON puts this exact text on the clipboard."
        />
      </div>
    </div>
  );
}
