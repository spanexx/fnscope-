import { useEffect, useMemo, useState } from 'react';
import { fetchScopeWatchers } from '../api';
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

  // Watchers are project state: reload on scope switch and drop stale rows.
  useEffect(() => {
    setRows([]);
    if (!scope || compatibility) return undefined;
    const controller = new AbortController();
    fetchScopeWatchers(scope, controller.signal)
      .then((next) => {
        if (!controller.signal.aborted) setRows(next);
      })
      .catch(() => {
        // An older server has no watcher route; the sticker simply stays hidden.
        if (!controller.signal.aborted) setRows([]);
      });
    return () => controller.abort();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scopeId, compatibility]);

  // Countdowns and stop notices stay live while the assistant panel is closed.
  useEffect(() => {
    if (!scope || compatibility) return undefined;
    const controller = new AbortController();
    const timer = window.setInterval(() => {
      fetchScopeWatchers(scope, controller.signal)
        .then((next) => {
          if (!controller.signal.aborted) setRows(next);
        })
        .catch(() => undefined);
    }, 1000);
    return () => {
      controller.abort();
      window.clearInterval(timer);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scopeId, compatibility]);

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
