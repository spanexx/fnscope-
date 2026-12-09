/**
 * Tiny takeover channel. The assistant layer owns any pending send prompt; the
 * terminal only announces that the user typed into that session first.
 */
export type TakeoverListener = (sessionId: string) => void;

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
