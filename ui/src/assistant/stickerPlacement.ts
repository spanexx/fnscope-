/**
 * Pure sticker placement: edge stickers always dock to the assistant panel's
 * left edge when it is open, and to the viewport right edge (or just left of
 * an open file-editor drawer) when it is closed. Only the vertical position is
 * draggable; floating and pop-out panels pin stickers inline inside the panel.
 */
export interface StickerPosition {
  top: number | null;
}

export const DEFAULT_STICKER_POSITION: StickerPosition = { top: null };

export interface StickerPlacementInput {
  inline: boolean;
  panelOpen: boolean;
  panelWidth: number;
  defaultTop?: number;
  position?: StickerPosition;
  /** Right-side space reserved for an open inspector/file-editor drawer. */
  rightClearance?: number;
}

export interface StickerPlacementLayout {
  placement: 'inline' | 'edge';
  rootClass: string;
  panelClass: string;
  buttonClass: string;
  style: { right?: number; top?: number } | undefined;
  draggable: boolean;
}

const STICKER_MARGIN = 8;
const STICKER_MIN_HEIGHT = 28;

export function normalizeStickerPosition(value: unknown): StickerPosition {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) {
    return { ...DEFAULT_STICKER_POSITION };
  }
  const record = value as Record<string, unknown>;
  const top =
    typeof record.top === 'number' && Number.isFinite(record.top)
      ? Math.round(record.top)
      : null;
  return { top };
}

/** Keeps a dragged sticker inside the viewport with a small edge margin. */
export function clampStickerTop(top: number, viewportHeight: number): number {
  const max = Math.max(STICKER_MARGIN, viewportHeight - STICKER_MIN_HEIGHT - STICKER_MARGIN);
  return Math.min(Math.max(STICKER_MARGIN, Math.round(top)), Math.round(max));
}

/** Clamps a drawer-clearance offset so the sticker stays reachable. */
export function clampStickerClearance(clearance: number, viewportWidth: number): number {
  return Math.min(
    Math.max(0, Math.round(clearance)),
    Math.max(0, Math.round(viewportWidth - 48))
  );
}

export function stickerPlacementLayout({
  inline,
  panelOpen,
  panelWidth,
  defaultTop = 0,
  position,
  rightClearance = 0,
}: StickerPlacementInput): StickerPlacementLayout {
  if (inline) {
    // Inline stickers live in the panel's sticker bar; their popovers float
    // below the button so opening one never reflows or pushes the transcript.
    return {
      placement: 'inline',
      rootClass: 'relative z-30 flex flex-row-reverse items-start',
      panelClass: 'absolute left-0 top-full z-40 mt-1',
      buttonClass: 'rounded-r-md border-l-0',
      style: undefined,
      draggable: false,
    };
  }
  const viewportHeight = typeof window !== 'undefined' ? window.innerHeight : 800;
  const viewportWidth = typeof window !== 'undefined' ? window.innerWidth : 1200;
  const top = clampStickerTop(position?.top ?? defaultTop, viewportHeight);
  if (!panelOpen) {
    const clearance = clampStickerClearance(rightClearance, viewportWidth);
    // Closed assistant: pinned to the viewport right edge, or just left of an
    // open file-editor drawer so code is never covered. Only vertical drag.
    return {
      placement: 'edge',
      rootClass:
        clearance > 0
          ? 'fixed z-30 flex items-start'
          : 'fixed z-30 flex items-start right-0',
      panelClass: 'mr-1',
      buttonClass: 'rounded-l-md border-r-0',
      style: clearance > 0 ? { top, right: clearance } : { top },
      draggable: true,
    };
  }
  // Open assistant: pinned to the panel's left edge regardless of any stored
  // horizontal offset; dragging only changes the vertical position.
  const right = clampStickerClearance(panelWidth, viewportWidth);
  return {
    placement: 'edge',
    rootClass: 'fixed z-30 flex items-start',
    panelClass: 'mr-1',
    buttonClass: 'rounded-l-md border-r-0',
    style: { top, right },
    draggable: true,
  };
}
