import { Eye } from 'lucide-react';
import type { WatcherScopeView } from './types';
import { useStickerDrag } from '../assistant/stickerDrag';
import { watcherStickerSummary, watcherStickerTargetId } from './presentation';

/**
 * Persistent watcher sticker: a compact tab on the assistant panel's inner or
 * outer edge that opens the watcher workspace on the most relevant profile.
 */
export default function WatcherSticker({
  rows,
  panelOpen,
  panelWidth = 0,
  rightClearance = 0,
  inline = false,
  onOpen,
}: {
  rows: readonly WatcherScopeView[];
  panelOpen: boolean;
  panelWidth?: number;
  /** Right-side space reserved for an open inspector/file-editor drawer. */
  rightClearance?: number;
  inline?: boolean;
  onOpen: () => void;
}) {
  const { layout, dragHandlers } = useStickerDrag({
    storageKey: 'watchers',
    inline,
    panelOpen,
    panelWidth,
    defaultTop: 168,
    rightClearance,
  });
  const summary = watcherStickerSummary(rows);
  if (!rows.length) return null;

  const dotTone = summary.alert
    ? 'bg-err'
    : summary.running
      ? 'animate-pulse bg-accent motion-reduce:animate-none'
      : summary.paused
        ? 'bg-warn'
        : summary.enabled > 0
          ? 'bg-ok'
          : 'bg-faint';
  const title = `${summary.enabled}/${summary.total} watchers on${
    summary.running ? ' · countdown active' : summary.paused ? ' · countdown paused' : ''
  } · open watcher workspace`;

  return (
    <div
      data-watcher-sticker={panelOpen ? 'docked' : 'floating'}
      data-watcher-sticker-tone={summary.tone}
      data-watcher-sticker-placement={layout.placement}
      data-watcher-sticker-target={watcherStickerTargetId(rows) ?? ''}
      style={layout.style}
      className={layout.rootClass}
    >
      <button
        type="button"
        {...dragHandlers}
        onClick={onOpen}
        aria-label="Open Watchers"
        title={`${title} · drag to move`}
        className={`${layout.buttonClass} inline-flex shrink-0 items-center gap-1 border border-line bg-panel/95 px-1.5 py-1 text-[10px] font-medium uppercase tracking-[0.06em] text-muted shadow-md backdrop-blur transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${layout.draggable ? 'cursor-grab touch-none select-none active:cursor-grabbing' : ''}`}
      >
        <Eye className="h-3 w-3 shrink-0 text-accent" aria-hidden="true" />
        <span>Watchers</span>
        <span aria-hidden="true" className={`h-1.5 w-1.5 shrink-0 rounded-full ${dotTone}`} />
      </button>
    </div>
  );
}
