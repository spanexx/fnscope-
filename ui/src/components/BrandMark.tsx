import React from 'react';
import { BRAND_MARK_DATA_URL } from './brandMarkAsset';

/**
 * The fnscope mark: the supplied golden target-eye artwork on its dark tile.
 *
 * The embedded 128px PNG is generated from apps/desktop/src-tauri/icon-source.png
 * so the header badge, favicon, taskbar and installers show identical artwork.
 */
export default function BrandMark({ className }: { className?: string }) {
  return (
    <img
      src={BRAND_MARK_DATA_URL}
      className={className}
      data-brand-mark="target-eye"
      alt="fnscope"
      draggable={false}
    />
  );
}
