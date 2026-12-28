/**
 * One drawer's invoke lifecycle. A token plus AbortController keeps a stale
 * response from overwriting the trace of the function now on screen.
 */
import { useCallback, useEffect, useRef, useState } from 'react';
import { invokeFunctionStream, repairArgsForFn } from '../api';
import type {
  FnRecord,
  InvokeReceiver,
  InvokeResponse,
  InvokeStage,
  ScopeDescriptor,
} from '../types/index';

export type InvokeOutcome =
  | { status: 'idle' }
  | { status: 'running'; stage: InvokeStage | null }
  | { status: 'done'; response: InvokeResponse; repaired: boolean }
  | { status: 'failed'; message: string };

export interface InvokeController {
  outcome: InvokeOutcome;
  running: boolean;
  run: (
    parsed: Record<string, unknown>,
    receiver?: InvokeReceiver
  ) => Promise<InvokeResponse | null>;
  reset: () => void;
}

function errorMessage(error: unknown): string {
  if (error instanceof Error) return error.message;
  return String(error);
}

function isAbortError(error: unknown): boolean {
  return error instanceof DOMException && error.name === 'AbortError';
}

export function useInvoke(
  scope: ScopeDescriptor,
  fn: FnRecord,
  live?: boolean | null
): InvokeController {
  const [outcome, setOutcome] = useState<InvokeOutcome>({ status: 'idle' });
  const controllerRef = useRef<AbortController | null>(null);
  const tokenRef = useRef(0);
  // Scope and function are separate manifest facts; either change invalidates a run.
  const identity = `${scope?.id ?? ''}\u0000${fn?.id ?? ''}`;

  const cancel = useCallback(() => {
    controllerRef.current?.abort();
    controllerRef.current = null;
    tokenRef.current += 1;
  }, []);

  useEffect(() => {
    cancel();
    setOutcome({ status: 'idle' });
  }, [identity, cancel]);

  // Closing the drawer unmounts the hook, so drop any in-flight request too.
  useEffect(() => cancel, [cancel]);

  const run = useCallback(
    async (parsed: Record<string, unknown>, receiver?: InvokeReceiver) => {
      const controller = new AbortController();
      cancel();
      controllerRef.current = controller;
      const token = ++tokenRef.current;
      setOutcome({ status: 'running', stage: null });

      const { args, repaired } = repairArgsForFn(fn, parsed);
      try {
        const response = await invokeFunctionStream(
          scope,
          fn.id,
          args,
          receiver,
          live,
          (stage) => {
            if (token === tokenRef.current) setOutcome({ status: 'running', stage });
          },
          controller.signal
        );
        if (token !== tokenRef.current) return null;
        setOutcome({ status: 'done', response, repaired });
        return response;
      } catch (error) {
        if (token !== tokenRef.current || controller.signal.aborted || isAbortError(error)) {
          return null;
        }
        setOutcome({ status: 'failed', message: errorMessage(error) });
        return null;
      } finally {
        if (token === tokenRef.current) controllerRef.current = null;
      }
    },
    [cancel, scope, fn, live]
  );

  const reset = useCallback(() => {
    cancel();
    setOutcome({ status: 'idle' });
  }, [cancel]);

  return { outcome, running: outcome.status === 'running', run, reset };
}
