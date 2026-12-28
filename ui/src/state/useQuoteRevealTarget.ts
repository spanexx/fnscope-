import { useCallback } from 'react';
import { LIVE_OPERATOR_OPEN_EVENT, quoteRevealTarget } from './quoteReveal';

interface UseQuoteRevealTargetOptions {
  liveOperatorEnabled: boolean;
  assistantOpen: boolean;
  setAssistantOpen: (open: boolean) => void;
  ensureAssistantReachable: () => Promise<'focused' | 'docked'>;
  setGoalOpen: (open: boolean) => void;
  setWatchersOpen: (open: boolean) => void;
  setWatchersInitialId: (id: string | null) => void;
}

/**
 * Reveals the composer surface that should receive a posted quote: the Live
 * Operator when it is enabled, otherwise the reachable Assistant panel. Neither
 * path closes the open file editor.
 */
export function useQuoteRevealTarget({
  liveOperatorEnabled,
  assistantOpen,
  setAssistantOpen,
  ensureAssistantReachable,
  setGoalOpen,
  setWatchersOpen,
  setWatchersInitialId,
}: UseQuoteRevealTargetOptions): () => void {
  return useCallback(() => {
    if (quoteRevealTarget(liveOperatorEnabled) === 'operator') {
      if (assistantOpen) setAssistantOpen(false);
      window.dispatchEvent(new CustomEvent(LIVE_OPERATOR_OPEN_EVENT));
      return;
    }
    setGoalOpen(false);
    setWatchersOpen(false);
    setWatchersInitialId(null);
    void ensureAssistantReachable().then((outcome) => {
      if (outcome === 'docked') setAssistantOpen(true);
    });
  }, [
    liveOperatorEnabled,
    assistantOpen,
    setAssistantOpen,
    ensureAssistantReachable,
    setGoalOpen,
    setWatchersOpen,
    setWatchersInitialId,
  ]);
}
