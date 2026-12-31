/**
 * Pure mapping from an assistant HTTP response to the visible error state.
 * Keeps non-final stop reasons distinct from the generic "no answer" fallback.
 */
import type { AssistantResponse } from '../types/index';

/** Normalizes a non-final engine reason into a human stop message. */
function stopReasonMessage(reason: string): string {
  const key = reason.trim().toLowerCase().replace(/[\s-]+/g, '_');
  if (key === 'cancelled' || key === 'canceled' || key === 'aborted' || key === 'stopped') {
    return 'Stopped: Cancelled';
  }
  if (key === 'step_limit' || key === 'steplimit' || key === 'max_steps') {
    return 'Stopped: Step limit';
  }
  if (key === 'permission_denied' || key === 'denied') {
    return 'Stopped: Permission denied';
  }
  if (key === 'interrupted' || key === 'timeout') return 'Stopped: Interrupted';
  if (key === 'error' || key === 'failed' || key === 'failure') return 'Stopped: Error';
  return reason ? `Stopped: ${reason}` : 'Stopped: Error';
}

/** True when the response reason means the engine did not finish normally. */
export function isNonFinalReason(reason: string | undefined): boolean {
  const key = (reason ?? '').trim().toLowerCase();
  return Boolean(key) && key !== 'final' && key !== 'complete' && key !== 'done';
}

/**
 * Returns the human error to surface for a response, or null when it ended
 * cleanly. `error` wins; a non-final `reason` is never replaced by the generic
 * "returned no answer" copy.
 */
export function assistantResponseError(
  response: Pick<AssistantResponse, 'ok' | 'error' | 'reason'>
): string | null {
  const raw = typeof response.error === 'string' ? response.error.trim() : '';
  if (raw) return raw;
  if (isNonFinalReason(response.reason)) {
    return stopReasonMessage(response.reason ?? 'error');
  }
  return null;
}
