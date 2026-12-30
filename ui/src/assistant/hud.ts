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

/** Gap between the floating checkpoint icon and its attached side panel. */
export const HUD_PANEL_GAP = 8;
/** Floor for the panel width on tiny viewports. */
export const HUD_PANEL_MIN_WIDTH = 160;
/** Preferred panel width for a normal prompt. */
export const HUD_PANEL_DESIRED_WIDTH = 420;
/** Preferred panel width for a multi-line prompt so it stays readable. */
export const HUD_PANEL_WIDE_WIDTH = 560;
/** User-resized Live Operator width bounds (0 means automatic width). */
export const HUD_PANEL_MIN_RESIZE = 280;
export const HUD_PANEL_MAX_RESIZE = 760;
/** Below this much room above, the panel prefers to hang below the icon. */
export const HUD_PANEL_MIN_ABOVE = 220;

/** Browser viewport in CSS pixels; a fixed fallback keeps SSR import safe. */
export function viewportSize(): { width: number; height: number } {
  if (typeof window === 'undefined') return { width: 1024, height: 768 };
  return { width: window.innerWidth, height: window.innerHeight };
}

/** Normalizes a persisted Live Operator panel width; 0 keeps automatic width. */
export function clampHudPanelWidth(value: number): number {
  if (!Number.isFinite(value) || value <= 0) return 0;
  return Math.min(HUD_PANEL_MAX_RESIZE, Math.max(HUD_PANEL_MIN_RESIZE, Math.round(value)));
}

/** Placement of the expanded surface maintaining its attachment to the checkpoint. */
export interface HudPanelLayout {
  /** Panel sits to the left of the icon, right edges 8px apart. */
  alignRight: boolean;
  /** Panel width clamped to the available side. */
  width: number;
  /** Panel hangs below the icon instead of growing above it. */
  placeBelow: boolean;
  /** Maximum panel height that still stays inside the viewport margins. */
  maxHeight: number;
}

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

/**
 * Places the expanded panel beside the checkpoint without ever detaching it or
 * letting reply content push the composer outside the viewport. Pure so the
 * attachment, side choice, flip and clamping rules stay testable.
 */
export function hudPanelLayout(
  icon: HudPoint,
  preferredWidth: number,
  viewport: { width: number; height: number }
): HudPanelLayout {
  // The panel stays 8px from the icon on whichever side has more room.
  const roomLeft = Math.max(0, icon.x - HUD_PANEL_GAP - HUD_MARGIN);
  const roomRight = Math.max(
    0,
    viewport.width - (icon.x + HUD_SIZE + HUD_PANEL_GAP) - HUD_MARGIN
  );
  const alignRight = roomLeft >= roomRight;
  const sideRoom = alignRight ? roomLeft : roomRight;
  const width = Math.max(HUD_PANEL_MIN_WIDTH, Math.min(preferredWidth, sideRoom));

  // Above the icon the panel is bottom-aligned with it; below the icon it starts
  // one gap under its bottom edge. Both keep HUD_MARGIN clear of the viewport.
  const roomAbove = Math.max(0, icon.y + HUD_SIZE - HUD_MARGIN);
  const roomBelow = Math.max(
    0,
    viewport.height - (icon.y + HUD_SIZE + HUD_PANEL_GAP) - HUD_MARGIN
  );
  const placeBelow = roomAbove < HUD_PANEL_MIN_ABOVE && roomBelow > roomAbove;
  const verticalRoom = placeBelow ? roomBelow : roomAbove;
  const maxHeight = Math.max(
    120,
    Math.min(viewport.height - HUD_MARGIN * 2, verticalRoom)
  );

  return { alignRight, width, placeBelow, maxHeight };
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

/** Recent non-empty turns shown in the HUD mini thread, oldest first. */
export function hudThreadTurns(turns: readonly Turn[], limit = 6): Turn[] {
  return turns
    .filter(
      (turn) =>
        (turn.role === 'user' || turn.role === 'assistant') &&
        typeof turn.content === 'string' &&
        turn.content.trim().length > 0
    )
    .slice(-limit);
}

/** Compact collapse of a reply for the subtle peek surface. */
export function hudReplyPreview(text: string, max = 180): string {
  const clean = hudPresentationText(text);
  if (clean.length <= max) return clean;
  return `${clean.slice(0, max - 1).trimEnd()}\u2026`;
}
