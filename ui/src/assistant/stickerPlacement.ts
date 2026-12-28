/**
 * Pure sticker placement: docked/closed stickers stay on the panel's outer edge
 * (or viewport right edge), while floating and pop-out panels pin them inside
 * the panel's left edge with popovers opening to the right.
 */
export interface StickerPosition {
  top: number | null;
  openRight: number | null;
}

export const DEFAULT_STICKER_POSITION: StickerPosition = { top: null, openRight: null };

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
  const rounded = (input: unknown) =>
    typeof input === 'number' && Number.isFinite(input) ? Math.round(input) : null;
  return { top: rounded(record.top), openRight: rounded(record.openRight) };
}

/** Keeps a dragged sticker inside the viewport with a small edge margin. */
export function clampStickerTop(top: number, viewportHeight: number): number {
  const max = Math.max(STICKER_MARGIN, viewportHeight - STICKER_MIN_HEIGHT - STICKER_MARGIN);
  return Math.min(Math.max(STICKER_MARGIN, Math.round(top)), Math.round(max));
}

/** Keeps a dragged open-panel sticker inside the viewport. */
export function clampStickerOpenRight(right: number, viewportWidth: number): number {
  return Math.min(Math.max(0, Math.round(right)), Math.max(0, Math.round(viewportWidth - 48)));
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
  const clearance = clampStickerClearance(rightClearance, viewportWidth);
  if (!panelOpen) {
    // Closed assistant: horizontal position stays pinned to the viewport right
    // edge, or just left of an open file-editor drawer so code is never covered.
    // Only the vertical position is user-draggable in this state.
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
  const right = Math.max(0, Math.round(position?.openRight ?? panelWidth));
  return {
    placement: 'edge',
    rootClass: 'fixed z-30 flex items-start',
    panelClass: 'mr-1',
    buttonClass: 'rounded-l-md border-r-0',
    style: { top, right },
    draggable: true,
  };
}
