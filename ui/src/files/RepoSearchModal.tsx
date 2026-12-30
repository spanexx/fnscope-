import React, { useEffect, useMemo, useRef, useState } from 'react';
import { FileSearch, Search, X } from 'lucide-react';
import { useFocusTrap } from '../state/useFocusTrap';
import { shortcutLabel } from '../state/shortcuts';
import {
  normalizeRepoSearchResult,
  searchRepository,
  type RepoSearchMatch,
} from './repoSearchApi';

interface RepoSearchModalProps {
  open: boolean;
  scopeId: string | null;
  scopeLabel?: string;
  onClose: () => void;
  onOpenMatch: (path: string, line: number) => void;
}

/** IDE-style repository keyword search modal with keyboard result navigation. */
export default function RepoSearchModal({
  open,
  scopeId,
  scopeLabel,
  onClose,
  onOpenMatch,
}: RepoSearchModalProps) {
  const dialogRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const [query, setQuery] = useState('');
  const [matches, setMatches] = useState<RepoSearchMatch[]>([]);
  const [truncated, setTruncated] = useState(false);
  const [scannedFiles, setScannedFiles] = useState(0);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [activeIndex, setActiveIndex] = useState(0);
  useFocusTrap(dialogRef, open, onClose, { initialFocus: true, restoreFocus: true });

  useEffect(() => {
    if (!open) return;
    setQuery('');
    setMatches([]);
    setTruncated(false);
    setScannedFiles(0);
    setError(null);
    setActiveIndex(0);
    const frame = window.requestAnimationFrame(() => inputRef.current?.focus());
    return () => window.cancelAnimationFrame(frame);
  }, [open, scopeId]);

  useEffect(() => {
    if (!open || !scopeId) return undefined;
    const needle = query.trim();
    if (!needle) {
      setMatches([]);
      setTruncated(false);
      setScannedFiles(0);
      setError(null);
      setLoading(false);
      return undefined;
    }
    const controller = new AbortController();
    const timer = window.setTimeout(() => {
      setLoading(true);
      setError(null);
      searchRepository(scopeId, needle, controller.signal)
        .then((result) => {
          if (controller.signal.aborted) return;
          const normalized = normalizeRepoSearchResult({
            ok: true,
            matches: result.matches,
            truncated: result.truncated,
            scannedFiles: result.scannedFiles,
          });
          setMatches(normalized.matches);
          setTruncated(normalized.truncated);
          setScannedFiles(normalized.scannedFiles);
          setActiveIndex(0);
        })
        .catch((caught) => {
          if (controller.signal.aborted) return;
          setMatches([]);
          setError(caught instanceof Error ? caught.message : String(caught));
        })
        .finally(() => {
          if (!controller.signal.aborted) setLoading(false);
        });
    }, 160);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [open, scopeId, query]);

  const grouped = useMemo(() => {
    const files: Array<{ path: string; rows: Array<{ match: RepoSearchMatch; index: number }> }> = [];
    matches.forEach((match, index) => {
      const last = files[files.length - 1];
      if (last && last.path === match.path) last.rows.push({ match, index });
      else files.push({ path: match.path, rows: [{ match, index }] });
    });
    return files;
  }, [matches]);

  if (!open) return null;

  function openMatch(match: RepoSearchMatch) {
    onOpenMatch(match.path, match.line);
    onClose();
  }

  return (
    <div
      className="fixed inset-0 z-[145] flex items-start justify-center bg-black/60 px-4 pt-[8vh] backdrop-blur-sm"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-label="Search repository"
        data-repo-search-dialog
        className="flex max-h-[76vh] w-full max-w-[720px] flex-col overflow-hidden rounded-xl border border-line-strong bg-surface shadow-2xl"
      >
        <div className="flex shrink-0 items-center gap-2 border-b border-line px-3 py-2.5">
          <Search className="h-4 w-4 shrink-0 text-accent" aria-hidden="true" />
          <input
            ref={inputRef}
            type="search"
            data-repo-search-input
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'ArrowDown') {
                event.preventDefault();
                setActiveIndex((index) => Math.min(matches.length - 1, index + 1));
              } else if (event.key === 'ArrowUp') {
                event.preventDefault();
                setActiveIndex((index) => Math.max(0, index - 1));
              } else if (event.key === 'Enter') {
                event.preventDefault();
                const match = matches[activeIndex];
                if (match) openMatch(match);
              }
            }}
            placeholder={`Search in ${scopeLabel || 'repository'}…`}
            aria-label="Search repository keywords"
            spellCheck={false}
            autoComplete="off"
            className="h-8 min-w-0 flex-1 bg-transparent text-[13.5px] text-ink placeholder:text-faint focus:outline-none"
          />
          <kbd className="hidden shrink-0 rounded border border-line bg-panel px-1.5 py-0.5 font-mono text-[10px] text-faint sm:inline">
            {shortcutLabel('Mod+Shift+F')}
          </kbd>
          <button
            type="button"
            aria-label="Close repository search"
            onClick={onClose}
            className="grid h-7 w-7 shrink-0 place-items-center rounded-md text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            <X className="h-4 w-4" aria-hidden="true" />
          </button>
        </div>
        <div className="flex shrink-0 items-center justify-between border-b border-line/70 px-3 py-1.5 font-mono text-[10.5px] text-faint">
          <span>
            {loading
              ? 'Searching…'
              : query.trim()
                ? `${matches.length}${truncated ? '+' : ''} match${matches.length === 1 ? '' : 'es'} in ${scannedFiles} files`
                : 'Type a keyword to search every editable file in this project.'}
          </span>
          <span className="hidden sm:inline">↑↓ navigate · Enter open · Esc close</span>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto p-1.5 [scrollbar-width:thin]">
          {error ? (
            <p className="api-banner-error mx-1 my-2 px-3 py-2 text-[12px]" data-repo-search-error>{error}</p>
          ) : !query.trim() ? (
            <p className="flex items-center justify-center gap-2 px-4 py-10 text-[12px] text-faint">
              <FileSearch className="h-4 w-4" aria-hidden="true" />
              Search code, config and docs across the active repository.
            </p>
          ) : !loading && matches.length === 0 ? (
            <p className="px-4 py-10 text-center text-[12px] text-faint">
              {`No matches for “${query.trim()}”.`}
            </p>
          ) : (
            grouped.map((file) => (
              <section key={file.path} className="mb-1.5">
                <button
                  type="button"
                  data-repo-search-file={file.path}
                  title={`Open ${file.path} at line ${file.rows[0].match.line}`}
                  onClick={() => openMatch(file.rows[0].match)}
                  className="flex w-full items-center gap-1.5 rounded px-2 py-1 text-left font-mono text-[10.5px] text-muted transition-colors hover:bg-raised/70 hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                >
                  <FileSearch className="h-3 w-3 shrink-0 text-faint" aria-hidden="true" />
                  <span className="truncate">{file.path}</span>
                  <span className="ml-auto shrink-0 text-faint">{file.rows.length}</span>
                </button>
                {file.rows.map(({ match, index }) => (
                  <button
                    key={`${match.path}:${match.line}`}
                    type="button"
                    data-repo-search-result={`${match.path}:${match.line}`}
                    onMouseEnter={() => setActiveIndex(index)}
                    onClick={() => openMatch(match)}
                    className={`flex w-full min-w-0 items-start gap-2 rounded-md px-2 py-1.5 text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                      index === activeIndex ? 'bg-active' : 'hover:bg-raised/70'
                    }`}
                  >
                    <span className="w-10 shrink-0 text-right font-mono text-[10.5px] text-faint">
                      {match.line}
                    </span>
                    <span className="min-w-0 flex-1 truncate font-mono text-[11.5px] text-ink">
                      {match.text}
                    </span>
                  </button>
                ))}
              </section>
            ))
          )}
        </div>
      </div>
    </div>
  );
}
