/** Scroll loyalty rules for the assistant thread, kept DOM-free for tests. */

/** Distance from the bottom that still counts as "following" the thread. */
export const STICK_THRESHOLD_PX = 56;

/** The part of an element we need to decide whether it is at the bottom. */
export interface ScrollMetrics {
  scrollTop: number;
  scrollHeight: number;
  clientHeight: number;
}

/** True when the viewport is within `threshold` pixels of the latest row. */
export function isNearBottom(
  metrics: ScrollMetrics,
  threshold = STICK_THRESHOLD_PX
): boolean {
  const distance = metrics.scrollHeight - metrics.scrollTop - metrics.clientHeight;
  return distance <= threshold;
}

/** Distance still hidden below the fold; never negative. */
export function distanceFromBottom(metrics: ScrollMetrics): number {
  return Math.max(0, metrics.scrollHeight - metrics.scrollTop - metrics.clientHeight);
}
