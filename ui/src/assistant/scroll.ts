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

/** Position-based lock decision shared by scroll handling and the jump pill. */
export function scrollLockState(
  metrics: ScrollMetrics,
  streaming = false,
  threshold = STICK_THRESHOLD_PX
): { locked: boolean; showJump: boolean; alert: boolean } {
  const distance = distanceFromBottom(metrics);
  const locked = isNearBottom(metrics, threshold);
  const showJump = !locked && distance > 80;
  return { locked, showJump, alert: streaming && showJump };
}

/**
 * Centers one transcript row inside its own list scroller without scrolling
 * ancestor panels (scrollIntoView can shift an overflow-hidden dock upward).
 */
export function scrollElementIntoViewInList(
  list: HTMLElement | null,
  node: HTMLElement
): void {
  if (!list) return;
  const listRect = list.getBoundingClientRect();
  const nodeRect = node.getBoundingClientRect();
  const target =
    list.scrollTop + (nodeRect.top - listRect.top) - (list.clientHeight - nodeRect.height) / 2;
  list.scrollTo({ top: Math.max(0, target), behavior: 'smooth' });
}
