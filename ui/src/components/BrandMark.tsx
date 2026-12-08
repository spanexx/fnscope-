import React from 'react';

/**
 * The fnscope mark: a function graph read through a magnifier holding </>.
 *
 * Geometry mirrors apps/desktop/src-tauri/icon-source.svg so the header badge
 * and the installed app icon stay the same artwork.
 */
export default function BrandMark({ className }: { className?: string }) {
  return (
    <svg
      viewBox="0 0 1024 1024"
      className={className}
      role="img"
      aria-label="fnscope"
      focusable="false"
    >
      <defs>
        <linearGradient id="fnscope-plate" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#24262b" />
          <stop offset="1" stopColor="#141519" />
        </linearGradient>
      </defs>
      <rect x="96" y="96" width="832" height="832" rx="196" fill="url(#fnscope-plate)" />
      <g fill="#9ea1a8">
        <rect x="340" y="312" width="176" height="116" rx="34" />
        <rect x="198" y="598" width="158" height="116" rx="28" />
        <rect x="392" y="598" width="158" height="116" rx="28" />
      </g>
      <g fill="none" stroke="#9ea1a8" strokeWidth="26" strokeLinecap="round" strokeLinejoin="round">
        <path d="M428 428 V598" />
        <path d="M428 536 H277 V598" />
      </g>
      <circle cx="664" cy="548" r="180" fill="#191a1e" stroke="#f1f2f4" strokeWidth="26" />
      <path d="M791 675 L897 781" stroke="#f1f2f4" strokeWidth="46" strokeLinecap="round" />
      <g
        fill="none"
        stroke="#ef7a2b"
        strokeWidth="30"
        strokeLinecap="round"
        strokeLinejoin="round"
      >
        <path d="M628 500 L576 560 L628 620" />
        <path d="M700 500 L752 560 L700 620" />
        <path d="M684 478 L640 642" />
      </g>
    </svg>
  );
}
