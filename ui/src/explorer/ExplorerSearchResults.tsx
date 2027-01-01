import React, { useEffect, useMemo, useState } from 'react';
import { FileSearch, SearchX } from 'lucide-react';
import EmptyState from '../components/EmptyState';
import { formatCount } from '../lib/format';
import { searchFunctions } from './entryPoints';
import { FunctionRow } from './FunctionList';
import type { EditorReveal } from '../files/editorReveal';
import { searchRepository, type RepoSearchResult } from '../files/repoSearchApi';
import type { FnGraph } from '../types/index';

interface ExplorerSearchResultsProps {
  graph: FnGraph | null;
  scopeId: string | null;
  query: string;
  selectedId: string | null;
  onSelect: (id: string) => void;
  onOpenFunction?: (id: string) => void;
  onOpenFile?: (path: string, reveal?: EditorReveal | null) => void;
}

/** One explorer search surface: matching functions plus file content matches. */
export default function ExplorerSearchResults({
  graph,
  scopeId,
  query,
  selectedId,
  onSelect,
  onOpenFunction,
  onOpenFile,
}: ExplorerSearchResultsProps) {
  const matchResult = useMemo(
    () => (graph ? searchFunctions(graph, query) : null),
    [graph, query]
  );
  const [content, setContent] = useState<RepoSearchResult | null>(null);
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    const trimmed = query.trim();
    if (!scopeId || !trimmed) {
      setContent(null);
      setLoading(false);
      return undefined;
    }
    const controller = new AbortController();
    setLoading(true);
    const timer = window.setTimeout(() => {
      void searchRepository(scopeId, trimmed, controller.signal)
        .then((result) => {
          if (!controller.signal.aborted) {
            setContent(result);
            setLoading(false);
          }
        })
        .catch(() => {
          if (!controller.signal.aborted) {
            setContent(null);
            setLoading(false);
          }
        });
    }, 180);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [scopeId, query]);

  const functionMatches = matchResult?.matches ?? [];
  const functionTotal = matchResult?.total ?? 0;
  const fileMatches = content?.matches ?? [];
  const nothing = functionTotal === 0 && !loading && fileMatches.length === 0;

  return (
    <div role="group" aria-label="Search results">
      <div className="flex items-center justify-between px-3 pb-1 pt-2">
        <span className="text-[12px] font-semibold uppercase tracking-[0.12em] text-muted">
          Search
        </span>
        <span className="font-mono text-[11.5px] text-faint">
          {formatCount(functionTotal)} functions
          {content ? ` \u00b7 ${formatCount(fileMatches.length)} file matches` : ''}
        </span>
      </div>
      {functionMatches.map((fn) => (
        <FunctionRow
          key={fn.id}
          fn={fn}
          selected={fn.id === selectedId}
          onSelect={onSelect}
          onOpen={onOpenFunction}
          query={query}
        />
      ))}
      {functionTotal > functionMatches.length ? (
        <p className="px-3 py-2 text-[12px] leading-4 text-faint">
          Showing {formatCount(functionMatches.length)} of {formatCount(functionTotal)} functions.
        </p>
      ) : null}
      {loading && functionTotal === 0 ? (
        <p className="px-3 py-2 text-[12px] text-faint">Searching files…</p>
      ) : null}
      {fileMatches.length > 0 ? (
        <section aria-label="File content matches" className="mt-1 border-t border-line/60 pt-1">
          <div className="flex items-center gap-1.5 px-3 py-1 text-[11px] font-semibold uppercase tracking-[0.12em] text-muted">
            <FileSearch className="h-3 w-3 text-faint" aria-hidden="true" />
            Files
            <span className="ml-auto font-mono font-normal normal-case tracking-normal text-faint">
              {fileMatches.length}
              {content?.truncated ? '+' : ''}
            </span>
          </div>
          {fileMatches.map((match) => (
            <button
              key={`${match.path}:${match.line}`}
              type="button"
              data-explorer-content-match={`${match.path}:${match.line}`}
              onClick={() =>
                onOpenFile?.(match.path, {
                  fnId: `search-${match.line}`,
                  startLine: match.line,
                  endLine: match.line,
                })
              }
              className="flex w-full min-w-0 items-start gap-2 px-3 py-1.5 text-left transition-colors hover:bg-wash focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-accent/50"
            >
              <span className="min-w-0 flex-1">
                <span className="block truncate font-mono text-[11px] text-faint">
                  {match.path}:{match.line}
                </span>
                <span className="block truncate font-mono text-[12px] text-ink">{match.text}</span>
              </span>
            </button>
          ))}
          {content?.truncated ? (
            <p className="px-3 py-2 text-[12px] leading-4 text-faint">
              Showing the first {fileMatches.length} file matches. Narrow the query to see more.
            </p>
          ) : null}
        </section>
      ) : null}
      {nothing ? (
        <EmptyState
          compact
          icon={<SearchX className="h-4 w-4" aria-hidden="true" />}
          title="No matches"
          description={`Nothing matches \u201c${query}\u201d in functions or file content.`}
        />
      ) : null}
    </div>
  );
}
