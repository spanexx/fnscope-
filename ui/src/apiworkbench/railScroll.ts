/** Directional scroll hints for API workbench rail sections (one-pixel tolerance). */
export function apiRailScrollEdges(
  scrollTop: number,
  clientHeight: number,
  scrollHeight: number
): { up: boolean; down: boolean } {
  return {
    up: scrollTop > 1,
    down: scrollTop + clientHeight < scrollHeight - 1,
  };
}
