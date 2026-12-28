/**
 * Pure sticker placement: docked/closed stickers stay on the panel's outer edge
 * (or viewport right edge), while floating and pop-out panels pin them inside
 * the panel's left edge with popovers opening to the right.
 */
export interface StickerPlacementInput {
  inline: boolean;
  panelOpen: boolean;
  panelWidth: number;
}

export interface StickerPlacementLayout {
  placement: 'inline' | 'edge';
  rootClass: string;
  panelClass: string;
  buttonClass: string;
  style: { right: number } | undefined;
}

export function stickerPlacementLayout({
  inline,
  panelOpen,
  panelWidth,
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
    };
  }
  return {
    placement: 'edge',
    rootClass: `fixed z-30 flex items-start ${panelOpen ? '' : 'right-0'}`,
    panelClass: 'mr-1',
    buttonClass: 'rounded-l-md border-r-0',
    style: panelOpen ? { right: panelWidth } : undefined,
  };
}
