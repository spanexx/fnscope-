import {
  isDestructiveEnvelope,
  previewAction,
  summarizeAction,
  validateEnvelope,
  type ActionEnvelope,
} from './types';

export type ActionStatus = 'done' | 'failed' | 'confirmation-required';

/** Result of one dispatch; callers switch on status instead of catching. */
export interface ActionOutcome {
  status: ActionStatus;
  message: string;
  envelope?: ActionEnvelope;
  data?: unknown;
  error?: string;
  preview?: string;
}

export type ActionHandler = (
  args: Record<string, unknown>,
  envelope: ActionEnvelope
) => unknown | Promise<unknown>;

/** Looks a handler up by `verb.action`; App keeps this fresh through a ref. */
export type HandlerResolver = (key: string, envelope: ActionEnvelope) => ActionHandler | undefined;

export interface DispatchOptions {
  /** Explicit user consent for a destructive action. */
  allow?: boolean;
}

export interface ActionBus {
  dispatch(input: unknown, options?: DispatchOptions): Promise<ActionOutcome>;
  dispatchAll(inputs: unknown[], options?: DispatchOptions): Promise<ActionOutcome[]>;
}

function resolverFrom(
  handlers: HandlerResolver | Record<string, ActionHandler>
): HandlerResolver {
  if (typeof handlers === 'function') return handlers;
  return (key) => handlers[key];
}

function failure(error: string, envelope?: ActionEnvelope): ActionOutcome {
  return { status: 'failed', message: error, error, ...(envelope ? { envelope } : {}) };
}

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/**
 * Creates the one dispatcher the shell uses. A handler lookup is a function so
 * the bus identity can stay stable while App replaces its callbacks each render.
 */
export function createActionBus(
  handlers: HandlerResolver | Record<string, ActionHandler>
): ActionBus {
  const resolve = resolverFrom(handlers);

  async function dispatch(input: unknown, options: DispatchOptions = {}): Promise<ActionOutcome> {
    const parsed = validateEnvelope(input);
    if (!parsed.ok) return failure(`Invalid action: ${parsed.error}`);
    const envelope = parsed.envelope;

    if (isDestructiveEnvelope(envelope) && options.allow !== true) {
      const preview = previewAction(envelope);
      return {
        status: 'confirmation-required',
        message: `Confirm: ${preview}`,
        envelope,
        preview,
      };
    }

    const handler = resolve(`${envelope.verb}.${envelope.action}`, envelope);
    if (!handler) return failure(`No handler is registered for ${envelope.verb}.${envelope.action}`, envelope);

    try {
      const data = await handler(envelope.args, envelope);
      return { status: 'done', message: summarizeAction(envelope), envelope, data };
    } catch (error) {
      return failure(errorText(error), envelope);
    }
  }

  async function dispatchAll(
    inputs: unknown[],
    options: DispatchOptions = {}
  ): Promise<ActionOutcome[]> {
    const outcomes: ActionOutcome[] = [];
    for (const input of inputs) {
      const outcome = await dispatch(input, options);
      outcomes.push(outcome);
      if (outcome.status !== 'done') break;
    }
    return outcomes;
  }

  return { dispatch, dispatchAll };
}
