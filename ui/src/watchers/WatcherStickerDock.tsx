import { useEffect, useMemo, useState } from 'react';
import { fetchScopeWatchers } from '../api';
import { canPollInBackground, pollIntervalMs } from '../state/polling';
import type { WatcherScopeView } from './types';
import { useAssistant } from '../assistant/AssistantProvider';
import WatcherSticker from './WatcherSticker';
import { watcherStickerTargetId } from './presentation';

/**
 * Mounts the watcher sticker outside the assistant panel dock; floating and
 * pop-out modes pass `inline` so it stays inside the panel instead. The dock
 * owns the scope poll and opens the watcher workspace on the target profile.
 */
export default function WatcherStickerDock({
  panelOpen,
  panelWidth,
  rightClearance = 0,
  inline = false,
  onOpenWatchers,
}: {
  panelOpen: boolean;
  panelWidth: number;
  /** Right-side space reserved for an open inspector/file-editor drawer. */
  rightClearance?: number;
  /** Render inside a floating or pop-out assistant panel. */
  inline?: boolean;
  /** Opens the watcher workspace, preferably on the target profile. */
  onOpenWatchers?: (watcherId?: string | null) => void;
}) {
  const { scope } = useAssistant();
  const [rows, setRows] = useState<WatcherScopeView[]>([]);
  const scopeId = scope?.id ?? null;
  const compatibility = scope?.compatibility === true;
  const targetId = useMemo(() => watcherStickerTargetId(rows), [rows]);
  const live = rows.some((row) => Boolean(row.countdown));

  // Watchers are project state: reload on scope switch and drop stale rows.
  useEffect(() => {
    setRows([]);
  }, [scopeId, compatibility]);

  // Countdowns stay fast; idle projects back off and hidden tabs skip fetches.
  useEffect(() => {
    if (!scope || compatibility) return undefined;
    const controller = new AbortController();
    const load = () => {
      if (!canPollInBackground()) return;
      fetchScopeWatchers(scope, controller.signal)
        .then((next) => {
          if (!controller.signal.aborted) setRows(next);
        })
        .catch(() => {
          // An older server has no watcher route; the sticker simply stays hidden.
          if (!controller.signal.aborted) setRows([]);
        });
    };
    load();
    const timer = window.setInterval(load, pollIntervalMs(live));
    const onVisibility = () => {
      if (!document.hidden) load();
    };
    const onWatcherRun = () => {
      if (!document.hidden) load();
    };
    document.addEventListener('visibilitychange', onVisibility);
    window.addEventListener('fnscope:watcher-run', onWatcherRun);
    return () => {
      controller.abort();
      window.clearInterval(timer);
      document.removeEventListener('visibilitychange', onVisibility);
      window.removeEventListener('fnscope:watcher-run', onWatcherRun);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scopeId, compatibility, live]);

  return (
    <WatcherSticker
      rows={rows}
      panelOpen={panelOpen}
      panelWidth={panelWidth}
      rightClearance={rightClearance}
      inline={inline}
      onOpen={() => onOpenWatchers?.(targetId)}
    />
  );
}
