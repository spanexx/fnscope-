/** Shared shape of one live invocation's visual replay. */

export type InvocationPhase = 'running' | 'revealing' | 'done' | 'failed';

export interface InvocationVisual {
  /** Function this run belongs to; other functions render no run state. */
  fnId: string;
  phase: InvocationPhase;
  /** Index into `stepIds`; -1 while waiting for the first step. */
  stepIndex: number;
  /** Manifest order first, then any extra trace entries. */
  stepIds: string[];
  /** Trace entry that failed, when the response identified one. */
  failedStepId: string | null;
  startedAt: number;
  finishedAt: number | null;
  ok: boolean | null;
}

export type RunStepState = 'idle' | 'pending' | 'active' | 'done' | 'failed';

/** Resolve one step's visual state without inventing a step that did not run. */
export function runStepState(
  run: InvocationVisual | null | undefined,
  fnId: string,
  index: number,
  stepId: string
): RunStepState {
  if (!run || run.fnId !== fnId) return 'idle';
  if (run.phase === 'done') return 'done';
  if (run.phase === 'failed') {
    const failedIndex = run.failedStepId
      ? run.stepIds.indexOf(run.failedStepId)
      : run.stepIds.length - 1;
    if (index === failedIndex) return 'failed';
    return index < failedIndex ? 'done' : 'pending';
  }
  if (run.phase === 'revealing') {
    if (index < run.stepIndex) return 'done';
    if (index === run.stepIndex) return 'active';
    return 'pending';
  }
  return 'pending';
}

/** One short status line for the header, canvas strip and drawer. */
export function runStatusText(run: InvocationVisual | null | undefined, total: number): string {
  if (!run) return '';
  if (run.phase === 'done') return 'Completed';
  if (run.phase === 'failed') return 'Failed';
  if (run.phase === 'revealing') {
    return `Step ${Math.min(run.stepIndex + 1, total)}/${total}`;
  }
  return 'Running';
}
