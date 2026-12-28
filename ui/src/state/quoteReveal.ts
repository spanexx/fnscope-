/** Pure target choice for revealing the surface that owns a posted quote. */

/** Window event that expands the floating Live Operator composer. */
export const LIVE_OPERATOR_OPEN_EVENT = 'fnscope:open-live-operator';

/** Live Operator wins when enabled; otherwise the assistant panel is revealed. */
export function quoteRevealTarget(liveOperatorEnabled: boolean): 'operator' | 'assistant' {
  return liveOperatorEnabled ? 'operator' : 'assistant';
}
