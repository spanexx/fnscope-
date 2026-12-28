import type { TerminalOwner } from '../types/index';

/**
 * Tiny takeover channel. The assistant layer owns any pending send prompt; the
 * terminal only announces that the user typed into that session first.
 */
export type TakeoverListener = (sessionId: string) => void;

/** Decides whether one real input event counts as taking over the prompt. */
export interface TakeoverGate {
  /**
   * True for every real key/paste in an agent session. A send prompt can appear
   * more than once per mount, so the gate must never burn itself out.
   */
  claim(): boolean;
}

/**
 * Protocol replies (focus reports, DA/DSR, OSC) never reach this gate: only a
 * real key or paste does, so a send chip cannot be cancelled by xterm chatter.
 */
export function createTakeoverGate(owner: TerminalOwner): TakeoverGate {
  return {
    claim() {
      return owner === 'agent';
    },
  };
}

const listeners = new Set<TakeoverListener>();

/** Announces one manual key in one session; blank ids are ignored. */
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
