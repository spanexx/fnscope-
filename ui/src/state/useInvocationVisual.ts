import { useCallback, useEffect, useRef, useState } from 'react';
import type { FnRecord, InvokeResponse } from '../types/index';
import type { InvocationVisual } from '../invoke/invocation';

/** Hold the running phase long enough to be seen even on a fast local call. */
const MIN_RUNNING_MS = 380;
/** Aim for a replay of about a second, bounded per step. */
const REVEAL_BUDGET_MS = 1100;
const MIN_STEP_MS = 140;
const MAX_STEP_MS = 300;
/** No-step responses still get a short visible working state. */
const NO_STEP_MS = 500;

interface InvocationVisualController {
  visual: InvocationVisual | null;
  begin: (fn: FnRecord) => void;
  settle: (fn: FnRecord, response: InvokeResponse | null) => void;
  reset: () => void;
}

/**
 * Replays the returned trace at a readable pace. It never invents steps: the
 * order comes from the manifest, then any extra trace entries.
 */
export function useInvocationVisual(): InvocationVisualController {
  const [visual, setVisual] = useState<InvocationVisual | null>(null);
  const visualRef = useRef<InvocationVisual | null>(null);
  const timers = useRef<number[]>([]);

  const clearTimers = useCallback(() => {
    for (const timer of timers.current) window.clearTimeout(timer);
    timers.current = [];
  }, []);

  const update = useCallback((next: InvocationVisual | null) => {
    visualRef.current = next;
    setVisual(next);
  }, []);

  const begin = useCallback(
    (fn: FnRecord) => {
      clearTimers();
      update({
        fnId: fn.id,
        phase: 'running',
        stepIndex: -1,
        stepIds: (fn.steps || []).map((step) => step.id).filter(Boolean),
        failedStepId: null,
        startedAt: Date.now(),
        finishedAt: null,
        ok: null,
      });
    },
    [clearTimers, update]
  );

  const settle = useCallback(
    (fn: FnRecord, response: InvokeResponse | null) => {
      const current = visualRef.current;
      if (!current || current.fnId !== fn.id) return;

      const traced = response?.trace || {};
      const manifestIds = (fn.steps || []).map((step) => step.id).filter(Boolean);
      // stdout/exception are trace details, not steps; keep them out of the replay.
      const extraIds = Object.keys(traced).filter(
        (id) => !manifestIds.includes(id) && !/^(stdout|stderr|exception)$/i.test(id)
      );
      const stepIds = [...manifestIds, ...extraIds];
      const ok = response?.ok === true;
      const failedTraceId =
        Object.entries(traced).find(([, entry]) =>
          /error|fail|exception|reject|timeout/i.test(String(entry.status))
        )?.[0] ?? null;
      // A trace-only failure (stdout/exception) still marks the last real step.
      const failedStepId = failedTraceId
        ? manifestIds.includes(failedTraceId)
          ? failedTraceId
          : manifestIds[manifestIds.length - 1] ?? null
        : !ok
          ? manifestIds[manifestIds.length - 1] ?? null
          : null;

      const elapsed = Date.now() - current.startedAt;
      const hold = Math.max(0, MIN_RUNNING_MS - elapsed);
      const perStep = stepIds.length
        ? Math.min(MAX_STEP_MS, Math.max(MIN_STEP_MS, Math.floor(REVEAL_BUDGET_MS / stepIds.length)))
        : 0;

      const finish = () => {
        const latest = visualRef.current;
        if (!latest || latest.fnId !== fn.id) return;
        update({
          ...latest,
          phase: ok ? 'done' : 'failed',
          stepIndex: stepIds.length,
          stepIds,
          failedStepId,
          ok,
          finishedAt: Date.now(),
        });
      };

      if (stepIds.length === 0) {
        timers.current.push(window.setTimeout(finish, Math.max(hold, NO_STEP_MS)));
        return;
      }

      const reveal = (index: number) => {
        const latest = visualRef.current;
        if (!latest || latest.fnId !== fn.id) return;
        if (index >= stepIds.length) {
          finish();
          return;
        }
        update({
          ...latest,
          phase: 'revealing',
          stepIndex: index,
          stepIds,
          failedStepId,
          ok,
        });
        timers.current.push(window.setTimeout(() => reveal(index + 1), perStep));
      };

      timers.current.push(window.setTimeout(() => reveal(0), hold));
    },
    [update]
  );

  const reset = useCallback(() => {
    clearTimers();
    update(null);
  }, [clearTimers, update]);

  useEffect(() => () => clearTimers(), [clearTimers]);

  return { visual, begin, settle, reset };
}
