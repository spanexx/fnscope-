import React, { useEffect, useMemo, useState } from 'react';
import { Check, ChevronsUpDown, MoreHorizontal } from 'lucide-react';
import { useToast } from '../components/Toast';
import {
  splitFilePath,
  fileTypeBadge,
  isNewFileChange,
  parseUnifiedDiff,
  type DiffSegment,
} from './streamFormat';
import type { ScopeEventStep, ScopeFileChange } from './agentEvents';

function DiffSegmentSpans({
  segments,
  kind,
}: {
  segments: DiffSegment[] | undefined;
  kind: 'add' | 'del' | 'context';
}) {
  if (!segments || !segments.length) return <span>{''}</span>;
  return (
    <>
      {segments.map((segment, index) => {
        if (!segment.changed) {
          return (
            <span key={index} className={kind === 'context' ? 'text-muted' : 'text-ink/85'}>
              {segment.text}
            </span>
          );
        }
        const tone =
          kind === 'add'
            ? 'rounded-[2px] bg-ok/30 text-ink'
            : kind === 'del'
              ? 'rounded-[2px] bg-err/35 text-ink'
              : 'text-muted';
        return (
          <span key={index} className={tone}>
            {segment.text}
          </span>
        );
      })}
    </>
  );
}

/** Recessed token-level unified diff with line numbers and gutter bars. */
function UnifiedDiff({ diff }: { diff: string }) {
  const rows = useMemo(() => parseUnifiedDiff(diff), [diff]);
  if (!rows.length) return null;
  return (
    <div
      data-diff-view
      className="max-h-[360px] overflow-auto overscroll-contain border-t border-line/70 bg-bg/70 font-mono text-[11.5px] leading-[1.65]"
    >
      <div className="min-w-max py-1.5">
        {rows.map((row, index) => {
          if (row.type === 'hunk') {
            return (
              <div
                key={index}
                className="px-3 py-0.5 text-[10.5px] text-faint/80"
              >
                {row.text}
              </div>
            );
          }
          const tone =
            row.type === 'add'
              ? 'border-l-2 border-l-ok bg-ok/[0.09]'
              : row.type === 'del'
                ? 'border-l-2 border-l-err bg-err/[0.10]'
                : 'border-l-2 border-l-transparent';
          const prefix = row.type === 'add' ? '+' : row.type === 'del' ? '-' : ' ';
          const prefixTone =
            row.type === 'add' ? 'text-ok' : row.type === 'del' ? 'text-err' : 'text-faint/70';
          return (
            <div key={index} data-diff-row={row.type} className={`flex items-start ${tone}`}>
              <span className="w-9 shrink-0 select-none pr-2 text-right text-[10.5px] tabular-nums text-faint/70">
                {row.oldLine ?? ''}
              </span>
              <span className="w-9 shrink-0 select-none pr-2 text-right text-[10.5px] tabular-nums text-faint/70">
                {row.newLine ?? ''}
              </span>
              <span className={`w-4 shrink-0 select-none ${prefixTone}`}>{prefix}</span>
              <span className="whitespace-pre pr-1">
                <DiffSegmentSpans segments={row.segments} kind={row.type} />
              </span>
            </div>
          );
        })}
      </div>
    </div>
  );
}

const FILE_BADGE_TONE: Record<string, string> = {
  TS: 'bg-info/20 text-info',
  TSX: 'bg-info/20 text-info',
  JS: 'bg-warn/20 text-warn',
  RS: 'bg-accent/20 text-accent',
  MD: 'bg-raised text-muted',
  JSON: 'bg-raised text-muted',
  CSS: 'bg-info/15 text-info',
};

interface FileEntry {
  key: string;
  file: ScopeFileChange;
}

/** One thin card listing consecutive changed files with expandable diffs. */
export default function FileEditCard({ steps }: { steps: ScopeEventStep[] }) {
  const { push } = useToast();
  const entries = useMemo<FileEntry[]>(() => {
    const out: FileEntry[] = [];
    for (const step of steps) {
      const files = step.files ?? (step.file ? [step.file] : []);
      files.forEach((file, index) => {
        out.push({ key: `${step.id}:${file.path}:${index}`, file });
      });
    }
    return out;
  }, [steps]);
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(
    () => new Set(entries.length ? [entries[0].key] : [])
  );
  const [copiedKey, setCopiedKey] = useState<string | null>(null);

  useEffect(() => {
    if (!entries.length) return;
    setExpanded((previous) => {
      if (previous.size) return previous;
      return new Set([entries[0].key]);
    });
  }, [entries]);

  if (!entries.length) return null;

  const toggle = (key: string) => {
    setExpanded((previous) => {
      const next = new Set(previous);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  };

  const copyPath = async (entry: FileEntry) => {
    try {
      await navigator.clipboard.writeText(entry.file.path);
      setCopiedKey(entry.key);
      window.setTimeout(
        () => setCopiedKey((current) => (current === entry.key ? null : current)),
        1200
      );
    } catch {
      push('Clipboard is unavailable; copy the path from the row', 'info');
    }
  };

  return (
    <li data-file-edit-card className="py-1">
      <div className="overflow-hidden rounded-xl border border-line bg-panel/50">
        {entries.map((entry, index) => {
          const file = entry.file;
          const open = expanded.has(entry.key);
          const { dir, name } = splitFilePath(file.path);
          const badge = fileTypeBadge(file.path);
          const badgeTone = FILE_BADGE_TONE[badge] ?? 'bg-raised text-muted';
          const isNew = isNewFileChange(file);
          return (
            <div
              key={entry.key}
              data-file-row={file.path}
              className={index === 0 ? '' : 'border-t border-line/60'}
            >
              <div className="flex min-w-0 items-center gap-2 px-3 py-2">
                <button
                  type="button"
                  aria-expanded={open}
                  onClick={() => toggle(entry.key)}
                  className="flex min-w-0 flex-1 items-center gap-2 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40"
                >
                  <span
                    className={`grid h-4 min-w-[22px] shrink-0 place-items-center rounded-[3px] px-1 font-mono text-[8.5px] font-bold leading-4 ${badgeTone}`}
                  >
                    {badge}
                  </span>
                  <span className="min-w-0 flex-1 truncate font-mono text-[12.5px]">
                    <span className="text-faint">{dir}</span>
                    <span className="font-semibold text-ink">{name}</span>
                  </span>
                  {isNew ? (
                    <span className="shrink-0 rounded border border-accent/50 px-1 py-px font-mono text-[8.5px] font-semibold tracking-[0.06em] text-accent">
                      NEW
                    </span>
                  ) : null}
                  {file.added > 0 ? (
                    <span className="shrink-0 font-mono text-[11.5px] tabular-nums text-ok">
                      +{file.added}
                    </span>
                  ) : null}
                  {file.removed > 0 ? (
                    <span className="shrink-0 font-mono text-[11.5px] tabular-nums text-err">
                      -{file.removed}
                    </span>
                  ) : null}
                </button>
                <button
                  type="button"
                  data-file-copy={file.path}
                  title="Copy file path"
                  aria-label={`Copy path of ${file.path}`}
                  onClick={() => void copyPath(entry)}
                  className="grid h-6 w-6 shrink-0 place-items-center rounded text-faint transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                >
                  {copiedKey === entry.key ? (
                    <Check className="h-3 w-3 text-ok" aria-hidden="true" />
                  ) : (
                    <MoreHorizontal className="h-3.5 w-3.5" aria-hidden="true" />
                  )}
                </button>
                <button
                  type="button"
                  data-file-toggle={file.path}
                  aria-expanded={open}
                  aria-label={open ? `Collapse diff for ${file.path}` : `Expand diff for ${file.path}`}
                  title={open ? 'Collapse diff' : 'Expand diff'}
                  onClick={() => toggle(entry.key)}
                  className="grid h-6 w-6 shrink-0 place-items-center rounded text-faint transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                >
                  <ChevronsUpDown className="h-3.5 w-3.5" aria-hidden="true" />
                </button>
              </div>
              {open ? <UnifiedDiff diff={file.diff} /> : null}
            </div>
          );
        })}
      </div>
    </li>
  );
}
