import type { ViewId } from '../types/index';

/** Canonical canvas view ids the UI renders. */
const VIEW_IDS: ViewId[] = ['story', 'map', 'split', 'raw', 'node'];

/**
 * Normalizes every agent spelling of a view onto the canonical `ViewId` set.
 *
 * `app.navigate` and `ui.switchView` are two entry points for one concept, so
 * `graph` collapses to `map`, `blueprint` to the Node swimlane canvas `node`,
 * `code` to `story` and `diff` to `split` instead of reaching the renderer as
 * unknown values.
 */
export function normalizeViewId(value: unknown): ViewId | null {
  if (typeof value !== 'string') return null;
  const raw = value.trim().toLowerCase();
  if ((VIEW_IDS as readonly string[]).includes(raw)) return raw as ViewId;
  if (raw === 'graph') return 'map';
  if (raw === 'blueprint') return 'node';
  if (raw === 'code') return 'story';
  if (raw === 'diff') return 'split';
  return null;
}
