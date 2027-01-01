import React from 'react';
import {
  Box,
  Database,
  FileCode2,
  Flag,
  MessageSquare,
  Sparkles,
} from 'lucide-react';
import type { ChangedArtifactRow, ChangedFileRow } from './sourceControlModel';

const BADGE_CLASS: Record<string, string> = {
  A: 'bg-ok/15 text-ok border-ok/40',
  M: 'bg-accent/15 text-accent border-accent/40',
  D: 'bg-err/15 text-err border-err/40',
};

function iconForKind(kind: string) {
  switch (kind) {
    case 'schema':
      return Database;
    case 'draft':
      return FileCode2;
    case 'goal':
      return Flag;
    case 'skill':
      return Sparkles;
    case 'annotation':
      return MessageSquare;
    case 'blueprint':
    case 'change_blueprint':
    default:
      return Box;
  }
}

/** Selectable changed-blueprint row; pending goal proposals show an approval chip. */
export function ArtifactRow({
  row,
  selected,
  onSelect,
}: {
  row: ChangedArtifactRow;
  selected: boolean;
  onSelect: () => void;
}) {
  const Icon = iconForKind(row.kind);
  const pendingApproval = row.pendingApproval === true;
  return (
    <button
      type="button"
      data-source-control-row="artifact"
      data-row-id={row.id}
      data-artifact-id={row.artifactId}
      data-artifact-kind={row.kind}
      data-pending-approval={pendingApproval ? 'true' : undefined}
      aria-pressed={selected}
      onClick={onSelect}
      className={`flex w-full items-start gap-2.5 rounded-lg border px-2.5 py-2 text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
        selected
          ? 'border-accent/40 bg-accent/10'
          : 'border-transparent hover:border-line hover:bg-raised/60'
      }`}
    >
      <Icon className="mt-0.5 h-4 w-4 shrink-0 text-muted" aria-hidden="true" />
      <span className="min-w-0 flex-1">
        <span className="block truncate text-[12.5px] font-medium text-ink">{row.title}</span>
        <span className="mt-0.5 block truncate text-[11px] text-muted">{row.subtitle}</span>
        {pendingApproval ? (
          <span
            data-source-control-approval
            className="mt-1 inline-flex items-center rounded border border-warn/40 bg-warn/10 px-1.5 py-0.5 text-[10px] font-medium text-warn"
          >
            Awaiting approval
          </span>
        ) : null}
      </span>
      <span
        className={`mt-0.5 rounded border px-1.5 py-0.5 font-mono text-[10px] ${BADGE_CLASS[row.badge]}`}
      >
        {row.badge}
      </span>
    </button>
  );
}

/** Selectable changed-file row grouped by path across ledger revisions. */
export function FileRow({
  row,
  selected,
  onSelect,
}: {
  row: ChangedFileRow;
  selected: boolean;
  onSelect: () => void;
}) {
  return (
    <button
      type="button"
      data-source-control-row="file"
      data-row-id={row.path}
      aria-pressed={selected}
      onClick={onSelect}
      className={`flex w-full items-start gap-2.5 rounded-lg border px-2.5 py-2 text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
        selected
          ? 'border-accent/40 bg-accent/10'
          : 'border-transparent hover:border-line hover:bg-raised/60'
      }`}
    >
      <FileCode2 className="mt-0.5 h-4 w-4 shrink-0 text-muted" aria-hidden="true" />
      <span className="min-w-0 flex-1">
        <span className="block truncate font-mono text-[12px] text-ink">{row.path}</span>
        <span className="mt-0.5 block text-[11px] text-muted">
          <span className="text-ok">+{row.addedLines}</span>{' '}
          <span className="text-err">−{row.removedLines}</span>
        </span>
      </span>
      <span
        className={`mt-0.5 rounded border px-1.5 py-0.5 font-mono text-[10px] ${BADGE_CLASS[row.badge]}`}
      >
        {row.badge}
      </span>
    </button>
  );
}
