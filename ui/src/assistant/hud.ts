/**
 * Pure geometry and presentation helpers for the floating Live Operator HUD.
 * Kept free of DOM access so the clamp, threshold and reply rules are testable.
 */
import { spokenSummary, type ActionChip } from './actions';
import type { Turn } from './AssistantProvider';

/** One screen-space position for the floating icon's top-left corner. */
export interface HudPoint {
  x: number;
  y: number;
}

/** Collapsed circular operator button; also the drag anchor. */
export const HUD_SIZE = 44;
/** Keeps the icon clear of every viewport edge. */
export const HUD_MARGIN = 12;
/** Below this distance a pointer gesture is a click, at or above it a drag. */
export const HUD_DRAG_THRESHOLD = 4;

/** Keeps the icon fully inside the viewport, even on a tiny window. */
export function clampHudPosition(
  point: HudPoint,
  viewport: { width: number; height: number }
): HudPoint {
  const maxX = Math.max(HUD_MARGIN, viewport.width - HUD_SIZE - HUD_MARGIN);
  const maxY = Math.max(HUD_MARGIN, viewport.height - HUD_SIZE - HUD_MARGIN);
  return {
    x: Math.min(maxX, Math.max(HUD_MARGIN, Math.round(point.x))),
    y: Math.min(maxY, Math.max(HUD_MARGIN, Math.round(point.y))),
  };
}

/** First render without a saved position sits in the bottom-right corner. */
export function defaultHudPosition(viewport: { width: number; height: number }): HudPoint {
  return clampHudPosition(
    { x: viewport.width - HUD_SIZE - HUD_MARGIN, y: viewport.height - HUD_SIZE - HUD_MARGIN },
    viewport
  );
}

/** A hand tremor is still a click; only real travel starts a drag. */
export function isHudDrag(start: HudPoint, end: HudPoint): boolean {
  return Math.hypot(end.x - start.x, end.y - start.y) >= HUD_DRAG_THRESHOLD;
}

/** Reuses the voice summary cleanup so the HUD never shows a markdown block. */
export function hudPresentationText(text: string): string {
  return spokenSummary(text);
}

/** The floating surface shows only the newest assistant answer. */
export function latestReply(turns: Turn[]): Turn | null {
  for (let index = turns.length - 1; index >= 0; index -= 1) {
    if (turns[index].role === 'assistant') return turns[index];
  }
  return null;
}

/** Consent cards that must stay visible until the user decides. */
export function pendingChips(turn: Turn | null): ActionChip[] {
  return (turn?.actions ?? []).filter((chip) => chip.status === 'confirmation-required');
}

/** Archive reference the drawer scrolls to when the HUD expands; null is fine. */
export function latestReplySeq(turns: Turn[]): number | null {
  const seq = latestReply(turns)?.seq;
  return typeof seq === 'number' && Number.isFinite(seq) ? seq : null;
}

/** The floating surface yields to the full drawer; only one composer is visible. */
export function hudVisible(enabled: boolean, drawerOpen: boolean): boolean {
  return enabled && !drawerOpen;
}
