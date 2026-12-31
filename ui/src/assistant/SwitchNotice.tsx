import React from 'react';
import { ArrowLeftRight } from 'lucide-react';
import type { SwitchNoticeEntry } from './switchNotices';

export interface SwitchNoticeListProps {
  notices: readonly SwitchNoticeEntry[];
}

/** Lightweight hairline divider announcing one model/effort/agent/runtime switch. */
export function SwitchNoticeRow({ notice }: { notice: SwitchNoticeEntry }) {
  return (
    <div
      data-assistant-switch-notice={notice.kind}
      role="status"
      className="flex min-w-0 items-center gap-2 py-1"
    >
      <span className="h-px min-w-0 flex-1 bg-line/70" aria-hidden="true" />
      <span className="inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap text-[12px] font-medium leading-4 text-muted">
        <ArrowLeftRight className="h-3 w-3 shrink-0 text-accent" aria-hidden="true" />
        {notice.label}
      </span>
      <span className="h-px min-w-0 flex-1 bg-line/70" aria-hidden="true" />
    </div>
  );
}

/** Renders active switch notices in timeline order; hidden when empty. */
export default function SwitchNoticeList({ notices }: SwitchNoticeListProps) {
  if (!notices.length) return null;
  return (
    <div data-assistant-switch-notices className="min-w-0">
      {notices.map((notice) => (
        <SwitchNoticeRow key={notice.id} notice={notice} />
      ))}
    </div>
  );
}
