/** Minimal shape needed to split enabled watcher rows for the side rail. */
export interface WatcherRailRow {
  enabled: boolean;
}

/** Enabled-only watcher rows plus the header and enable-hint counts. */
export interface WatcherRailSummary<T extends WatcherRailRow> {
  visible: T[];
  enabledCount: number;
  disabledCount: number;
  total: number;
}

/** Filters the side rail to enabled watchers while preserving total/off counts. */
export function watcherRailSummary<T extends WatcherRailRow>(
  rows: readonly T[]
): WatcherRailSummary<T> {
  const visible = rows.filter((row) => row.enabled === true);
  return {
    visible,
    enabledCount: visible.length,
    disabledCount: rows.length - visible.length,
    total: rows.length,
  };
}

/** Directional scroll hints with a one-pixel tolerance for subpixel layouts. */
export function scrollEdges(
  scrollTop: number,
  clientHeight: number,
  scrollHeight: number
): { up: boolean; down: boolean } {
  return {
    up: scrollTop > 1,
    down: scrollTop + clientHeight < scrollHeight - 1,
  };
}
