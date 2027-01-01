import React from 'react';
import { ChevronDown, Search, X } from 'lucide-react';
import type {
  ChangedArtifactRow,
  ChangedFileRow,
  SourceControlFilter,
} from './sourceControlModel';
import { ArtifactRow, FileRow } from './SourceControlRows';

interface SourceControlNavProps {
  filtered: SourceControlFilter;
  totalArtifacts: number;
  totalFiles: number;
  query: string;
  onQueryChange: (value: string) => void;
  blueprintsOpen: boolean;
  filesOpen: boolean;
  onToggleBlueprints: () => void;
  onToggleFiles: () => void;
  selectedArtifactId?: string;
  selectedFileId?: string;
  onSelectArtifact: (row: ChangedArtifactRow) => void;
  onSelectFile: (row: ChangedFileRow) => void;
  blueprintLabel: string;
  fileLabel: string;
}

function SectionHeader({
  section,
  label,
  count,
  total,
  open,
  onToggle,
}: {
  section: 'blueprints' | 'files';
  label: string;
  count: number;
  total: number;
  open: boolean;
  onToggle: () => void;
}) {
  return (
    <button
      type="button"
      data-source-control-section={section}
      aria-expanded={open}
      onClick={onToggle}
      className="mb-2 flex w-full items-center gap-2 rounded px-1 py-1 text-left font-mono text-[10px] uppercase tracking-[0.12em] text-faint transition-colors hover:text-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
    >
      <ChevronDown
        className={`h-3 w-3 shrink-0 transition-transform ${open ? '' : '-rotate-90'}`}
        aria-hidden="true"
      />
      <span>{label}</span>
      <span
        data-source-control-section-count={section}
        className="rounded bg-raised px-1 text-[9.5px] text-muted"
      >
        {count !== total ? `${count}/${total}` : total}
      </span>
    </button>
  );
}

/** Search box plus collapsible blueprint/file lists for the Changes tab. */
export default function SourceControlNav({
  filtered,
  totalArtifacts,
  totalFiles,
  query,
  onQueryChange,
  blueprintsOpen,
  filesOpen,
  onToggleBlueprints,
  onToggleFiles,
  selectedArtifactId,
  selectedFileId,
  onSelectArtifact,
  onSelectFile,
  blueprintLabel,
  fileLabel,
}: SourceControlNavProps) {
  const trimmed = query.trim();
  const emptySearch = filtered.active && filtered.totalMatches === 0;
  return (
    <div data-source-control-nav>
      <div className="relative mb-3">
        <Search
          className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-faint"
          aria-hidden="true"
        />
        <input
          type="search"
          value={query}
          onChange={(event) => onQueryChange(event.target.value)}
          placeholder="Search changes…"
          aria-label="Search changes"
          data-source-control-search
          className="w-full rounded-lg border border-line bg-bg py-1.5 pl-8 pr-8 text-[12px] text-ink placeholder:text-faint focus-visible:border-accent/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/30 [&::-webkit-search-cancel-button]:hidden"
        />
        {query ? (
          <button
            type="button"
            data-source-control-search-clear
            aria-label="Clear search"
            onClick={() => onQueryChange('')}
            className="absolute right-1.5 top-1/2 -translate-y-1/2 rounded p-1 text-faint transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            <X className="h-3 w-3" aria-hidden="true" />
          </button>
        ) : null}
      </div>

      {emptySearch ? (
        <div
          data-source-control-search-empty
          className="mb-3 rounded-lg border border-dashed border-line px-3 py-2 text-[11.5px] text-muted"
        >
          No changes match “{trimmed}”.
          <button
            type="button"
            onClick={() => onQueryChange('')}
            className="ml-2 text-accent hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            Clear search
          </button>
        </div>
      ) : null}

      <SectionHeader
        section="blueprints"
        label={blueprintLabel}
        count={filtered.artifacts.length}
        total={totalArtifacts}
        open={blueprintsOpen}
        onToggle={onToggleBlueprints}
      />
      {blueprintsOpen ? (
        <div data-source-control-section-body="blueprints" className="space-y-1">
          {filtered.artifacts.length === 0 ? (
            <p className="px-2 py-1 text-[11px] text-faint">
              {trimmed ? 'No matching blueprint changes.' : 'No blueprint changes.'}
            </p>
          ) : (
            filtered.artifacts.map((row) => (
              <ArtifactRow
                key={row.id}
                row={row}
                selected={selectedArtifactId === row.id}
                onSelect={() => onSelectArtifact(row)}
              />
            ))
          )}
        </div>
      ) : null}

      <div className="mt-4">
        <SectionHeader
          section="files"
          label={fileLabel}
          count={filtered.files.length}
          total={totalFiles}
          open={filesOpen}
          onToggle={onToggleFiles}
        />
        {filesOpen ? (
          <div data-source-control-section-body="files" className="space-y-1">
            {filtered.files.length === 0 ? (
              <p className="px-2 py-1 text-[11px] text-faint">
                {trimmed ? 'No matching file changes.' : 'No file changes.'}
              </p>
            ) : (
              filtered.files.map((row) => (
                <FileRow
                  key={row.id}
                  row={row}
                  selected={selectedFileId === row.id}
                  onSelect={() => onSelectFile(row)}
                />
              ))
            )}
          </div>
        ) : null}
      </div>
    </div>
  );
}
