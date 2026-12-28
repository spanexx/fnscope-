import { useEffect, useState } from 'react';

/** Gap kept between an edge sticker and an open inspector drawer. */
const STICKER_DRAWER_GAP = 6;
/** Narrowest viewport allowance so a clearance offset never hides the tab. */
const STICKER_VIEWPORT_MARGIN = 52;

function measureDrawerClearance(): number {
  if (typeof window === 'undefined') return 0;
  const drawer = document.querySelector<HTMLElement>('.ws-drawer[data-open="true"]');
  if (!drawer) return 0;
  const rect = drawer.getBoundingClientRect();
  if (rect.width <= 0 || rect.height <= 0) return 0;
  const raw = Math.round(window.innerWidth - rect.left) + STICKER_DRAWER_GAP;
  return Math.max(0, Math.min(raw, Math.max(0, window.innerWidth - STICKER_VIEWPORT_MARGIN)));
}

/**
 * Tracks the live right-side clearance of an open inspector drawer so edge
 * stickers dock just left of the editor instead of covering its code.
 */
export function useDrawerClearance(active: boolean): number {
  const [clearance, setClearance] = useState(0);
  useEffect(() => {
    if (!active || typeof window === 'undefined') {
      setClearance(0);
      return undefined;
    }
    let frame = 0;
    const schedule = () => {
      if (frame) return;
      frame = window.requestAnimationFrame(() => {
        frame = 0;
        setClearance(measureDrawerClearance());
      });
    };
    schedule();
    window.addEventListener('resize', schedule);
    const drawer = document.querySelector<HTMLElement>('.ws-drawer');
    const observer =
      typeof ResizeObserver !== 'undefined' && drawer ? new ResizeObserver(schedule) : null;
    if (observer && drawer) observer.observe(drawer);
    const mutation =
      typeof MutationObserver !== 'undefined' && drawer
        ? new MutationObserver(schedule)
        : null;
    if (mutation && drawer) {
      mutation.observe(drawer, { attributes: true, attributeFilter: ['data-open', 'data-expanded'] });
    }
    return () => {
      if (frame) window.cancelAnimationFrame(frame);
      window.removeEventListener('resize', schedule);
      observer?.disconnect();
      mutation?.disconnect();
    };
  }, [active]);
  return clearance;
}
