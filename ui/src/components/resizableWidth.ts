/** Width limits for a drag-resizable side panel. */
export interface ResizableWidthBounds {
  min: number;
  max: number;
  /** Space kept for the neighbouring pane so narrow windows stay usable. */
  reserve: number;
}

/**
 * Clamps a desired side-panel width to its fixed bounds and, when a viewport
 * width is known, leaves at least `reserve` pixels for the neighbouring pane.
 */
export function clampResizableWidth(
  value: number,
  bounds: ResizableWidthBounds,
  viewport?: number | null
): number {
  const min = Math.max(0, bounds.min);
  const viewportLimit =
    typeof viewport === 'number' && Number.isFinite(viewport) && viewport > 0
      ? Math.max(min, viewport - Math.max(0, bounds.reserve))
      : Number.POSITIVE_INFINITY;
  const max = Math.max(min, Math.min(bounds.max, viewportLimit));
  const numeric = Number.isFinite(value) ? value : min;
  return Math.round(Math.max(min, Math.min(max, numeric)));
}
