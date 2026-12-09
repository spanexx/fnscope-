import type { TerminalOwner } from '../lib/types';

/**
 * Tiny takeover channel. The assistant layer owns any pending send prompt; the
 * terminal only announces that the user typed into that session first.
 */
export type TakeoverListener = (sessionId: string) => void;

/** One claim per mount, and only for an agent-owned session. */
export interface TakeoverGate {
  /** True exactly once, and only when the session belongs to the agent. */
  claim(): boolean;
}

/**
 * Protocol replies (focus reports, DA/DSR, OSC) never reach this gate: only a
 * real key or paste does, so a send chip cannot be cancelled by xterm chatter.
 */
export function createTakeoverGate(owner: TerminalOwner): TakeoverGate {
  let claimed = false;
  return {
    claim() {
      if (owner !== 'agent' || claimed) return false;
      claimed = true;
      return true;
    },
  };
}

const listeners = new Set<TakeoverListener>();

/** Announces the first manual key in one session; blank ids are ignored. */
export function reportTakeover(sessionId: string): void {
  const id = sessionId.trim();
  if (!id) return;
  for (const listener of [...listeners]) {
    try {
      listener(id);
    } catch {
      // One broken listener must not stop the others from cancelling.
    }
  }
}

/** Subscribes to takeover events; returns the unsubscribe function. */
export function subscribeTakeover(listener: TakeoverListener): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}
