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

/** Persisted width and height of the expanded floating operator card. */
export interface HudSize {
  width: number;
  height: number;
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

/** Gap between the floating icon and its expanded card. */
export const HUD_CARD_GAP = 8;
/** First-open card footprint before the user drags its resize grip. */
export const HUD_CARD_DEFAULT_WIDTH = 420;
export const HUD_CARD_DEFAULT_HEIGHT = 320;

/** Shrinks a saved card size so the whole card stays inside the current viewport. */
export function fitHudCardSize(
  size: HudSize,
  viewport: { width: number; height: number }
): HudSize {
  const maxWidth = Math.max(160, viewport.width - HUD_MARGIN * 2);
  const maxHeight = Math.max(120, viewport.height - HUD_MARGIN * 2);
  return {
    width: Math.min(Math.max(160, Math.round(size.width)), maxWidth),
    height: Math.min(Math.max(120, Math.round(size.height)), maxHeight),
  };
}

/** Keeps the whole expanded card inside the viewport, including its resize grip. */
export function clampHudCardPosition(
  point: HudPoint,
  size: HudSize,
  viewport: { width: number; height: number }
): HudPoint {
  const maxX = Math.max(HUD_MARGIN, viewport.width - size.width - HUD_MARGIN);
  const maxY = Math.max(HUD_MARGIN, viewport.height - size.height - HUD_MARGIN);
  return {
    x: Math.min(maxX, Math.max(HUD_MARGIN, Math.round(point.x))),
    y: Math.min(maxY, Math.max(HUD_MARGIN, Math.round(point.y))),
  };
}

/** First-open card sits beside the icon with a preference for the left side. */
export function defaultHudCardPosition(
  icon: HudPoint,
  size: HudSize,
  viewport: { width: number; height: number }
): HudPoint {
  let x = icon.x - HUD_CARD_GAP - size.width;
  if (x < HUD_MARGIN) x = icon.x + HUD_SIZE + HUD_CARD_GAP;
  const y = icon.y + HUD_SIZE - size.height;
  return clampHudCardPosition({ x, y }, size, viewport);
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

/** Height of one composer text line; 13 px at 1.5 line-height, rounded up. */
export const COMPOSER_LINE_HEIGHT = 20;
/** Vertical padding of the composer textarea, included by `scrollHeight`. */
export const COMPOSER_PADDING_Y = 4;
/** Rows a pasted prompt shows before it scrolls internally. */
export const COMPOSER_MAX_ROWS = 6;
/** Rows the explicit expand toggle exposes for a very long prompt. */
export const COMPOSER_EXPANDED_ROWS = 16;

/** Text height only, so the composer padding is not counted as a line. */
export function composerContentHeight(scrollHeight: number): number {
  const height = Number.isFinite(scrollHeight) ? scrollHeight : 0;
  return Math.max(0, height - COMPOSER_PADDING_Y);
}

/**
 * Rows the textarea needs for `scrollHeight`, clamped so a long paste scrolls
 * instead of pushing the composer over the canvas.
 */
export function composerRows(scrollHeight: number, expanded: boolean): number {
  const max = expanded ? COMPOSER_EXPANDED_ROWS : COMPOSER_MAX_ROWS;
  const raw = Number.isFinite(scrollHeight) ? Math.ceil(scrollHeight / COMPOSER_LINE_HEIGHT) : 1;
  return Math.max(1, Math.min(max, raw));
}

/** A wrapped or multi-line prompt widens the floating card so every line is readable. */
export function composerWide(value: string, rows: number): boolean {
  return rows > 1 || value.includes('\n');
}

/** The expand/collapse control appears only when the prompt exceeds the six-row window. */
export function showsComposerToggle(contentRows: number): boolean {
  return contentRows > COMPOSER_MAX_ROWS;
}
