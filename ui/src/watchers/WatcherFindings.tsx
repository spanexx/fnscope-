import Badge from '../components/Badge';
import type { WatcherFinding } from './types';

/** Open findings list for the selected watcher profile. */
export default function WatcherFindings({ items }: { items: WatcherFinding[] }) {
    if (!items.length) {
      return (
        <p className="rounded-md border border-line/70 bg-bg/40 px-3 py-2 text-[12px] text-muted">
          No open findings for this watcher.
        </p>
      );
    }
    return (
      <ul className="space-y-1.5" data-watcher-dialog-findings-list>
        {items.map((finding) => (
          <li
            key={finding.key}
            className="flex min-w-0 items-start gap-2 rounded-md border border-line/80 bg-bg/40 px-2.5 py-2"
          >
            <Badge
              tone={
                finding.severity === 'error'
                  ? 'err'
                  : finding.severity === 'warn'
                    ? 'warn'
                    : 'accent'
              }
            >
              {finding.severity}
            </Badge>
            <span className="min-w-0 break-words text-[12px] leading-5 text-muted">
              <span className="font-medium text-ink">{finding.title}</span>
              {finding.detail ? ` · ${finding.detail}` : ''}
            </span>
          </li>
        ))}
      </ul>
    );
  }
