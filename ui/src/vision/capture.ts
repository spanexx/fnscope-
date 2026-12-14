import { toJpeg } from 'html-to-image';
import type { ViewportTarget } from './gate';

export interface ViewportCapture {
  /** JPEG data URL, max 1024 px wide, quality 0.62. */
  data: string;
  /** JPEG MIME + base64 bytes for a `UiCommand` image acknowledgement. */
  image: { mime: 'image/jpeg'; data: string };
  target: 'canvas' | 'drawer';
  width: number;
  height: number;
}

/** Splits one `data:image/...;base64,...` URL into MIME + base64 bytes. */
export function imageFromDataUrl(dataUrl: string): { mime: string; data: string } | null {
  const match = /^data:(image\/[a-zA-Z0-9.+-]+);base64,(.+)$/s.exec(dataUrl.trim());
  if (!match) return null;
  return { mime: match[1].toLowerCase(), data: match[2] };
}

/** Chooses the open drawer when asked, otherwise the canvas anchor. */
export function resolveViewportTarget(target: ViewportTarget = 'auto'): 'canvas' | 'drawer' {
  if (target === 'canvas' || target === 'drawer') return target;
  return document.querySelector('#fnscope-drawer[data-open="true"]') ? 'drawer' : 'canvas';
}

/** Captures one compact viewport image; the caller decides when to attach it. */
export async function captureViewport(target: ViewportTarget = 'auto'): Promise<ViewportCapture> {
  const resolved = resolveViewportTarget(target);
  const node =
    resolved === 'drawer'
      ? document.querySelector<HTMLElement>('#fnscope-drawer[data-open="true"]')
      : document.querySelector<HTMLElement>('#fnscope-canvas');
  if (!node) throw new Error(`The ${resolved} is not visible right now.`);
  const rect = node.getBoundingClientRect();
  if (rect.width < 32 || rect.height < 32) {
    throw new Error(`The ${resolved} has no visible area to capture.`);
  }
  const pixelRatio = Math.min(1, 1024 / rect.width);
  const background = getComputedStyle(node).backgroundColor;
  const data = await toJpeg(node, {
    quality: 0.62,
    pixelRatio,
    backgroundColor: background && background !== 'rgba(0, 0, 0, 0)' ? background : '#1b1917',
    cacheBust: true,
  });
  const image = imageFromDataUrl(data);
  if (!image) throw new Error('The viewport capture did not produce a valid JPEG.');
  return {
    data,
    image: { mime: 'image/jpeg', data: image.data },
    target: resolved,
    width: Math.round(rect.width * pixelRatio),
    height: Math.round(rect.height * pixelRatio),
  };
}
