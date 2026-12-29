import { useEffect } from 'react';

/** Controls that must not count as "clicking away" from the full assistant. */
const CLICK_AWAY_EXCLUDE = [
  '#fnscope-assistant-dock',
  '[aria-controls="fnscope-assistant-dock"]',
  '[data-live-operator]',
  '[data-tasks-sticker]',
  '[data-watcher-sticker]',
  '[role="dialog"]',
].join(', ');

/**
 * Closes the full assistant when the pointer lands outside its panel and the
 * controls that open or dock beside it (assistant toggle, HUD, stickers, dialogs).
 */
export function useAssistantClickAway(active: boolean, onClose: () => void): void {
  useEffect(() => {
    if (!active) return undefined;
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target;
      if (!(target instanceof Element)) return;
      if (target.closest(CLICK_AWAY_EXCLUDE)) return;
      onClose();
    };
    window.addEventListener('pointerdown', onPointerDown, true);
    return () => window.removeEventListener('pointerdown', onPointerDown, true);
  }, [active, onClose]);
}
