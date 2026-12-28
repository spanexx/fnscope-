/** Pure helpers for the watcher workspace controller and dialog state. */
import type { WatcherProfileView, WatcherScopeView } from './types';
import { watcherStickerTargetId } from './rules';

/** Converts unknown thrown values into the banner text shown in the dialog. */
export function watcherErrorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/**
 * Picks the initial profile: opener id, then live sticker target, then first row.
 * Keeps selection deterministic when the dialog opens or the project changes.
 */
export function initialWatcherSelection(
  profiles: readonly WatcherProfileView[],
  scopeRows: readonly WatcherScopeView[],
  initialWatcherId: string | null
): string | null {
  const preferred = (initialWatcherId ?? '').trim();
  const target = watcherStickerTargetId(scopeRows);
  return (
    (preferred && profiles.some((profile) => profile.id === preferred) ? preferred : null) ??
    (target && profiles.some((profile) => profile.id === target) ? target : null) ??
    profiles[0]?.id ??
    null
  );
}
