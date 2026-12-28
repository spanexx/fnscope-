import React, { useEffect, useState } from 'react';
import {
  ArrowUpRight,
  CornerUpLeft,
  FileCode,
  Hash,
  ListOrdered,
  Play,
  Copy,
  Sparkles,
  X,
} from 'lucide-react';
import Badge from '../components/Badge';
import Button from '../components/Button';
import { AnnotateTargetButton } from '../annotations/AnnotationsContext';
import { useToast } from '../components/Toast';
import { useAssistantActions } from '../assistant';
import { fetchFilePeek, fetchSymbolBreadcrumbs } from '../api';
import { isEntryPointCandidate, languageForPath } from '../graph/graph';
import type { InvocationVisual } from '../invoke/invocation';
import type {
  FilePeekView,
  FnRecord,
  ScopeDescriptor,
  SymbolBreadcrumbView,
  SymbolTraceView,
} from '../types/index';
import { moduleLabel, signature } from './helpers';
import { breadcrumbBadge, hasBreadcrumbDetail } from './breadcrumbBadge';
import RunStatus from './RunStatus';

interface HeaderCardProps {
  fn: FnRecord;
  scope?: ScopeDescriptor | null;
  onInvoke: () => void;
  run?: InvocationVisual | null;
}

/** Story header: every badge, signature and count comes from the selected record. */
export default function HeaderCard({ fn, scope, onInvoke, run }: HeaderCardProps) {
  const { push } = useToast();
  const assistant = useAssistantActions();
  const language = languageForPath(fn.filePath);
  const pure = fn.purity === 'pure';
  const entry = isEntryPointCandidate(fn);
  const callerCount = (fn.calledBy || []).length;
  const [trace, setTrace] = useState<SymbolTraceView | null>(null);
  const [open, setOpen] = useState(false);
  const [peek, setPeek] = useState<FilePeekView | null>(null);
  const [peekError, setPeekError] = useState<string | null>(null);

  useEffect(() => {
    if (!scope || scope.compatibility) {
      setTrace(null);
      return undefined;
    }
    const controller = new AbortController();
    fetchSymbolBreadcrumbs(scope, fn.name, fn.filePath, controller.signal)
      .then((next) => {
        if (!controller.signal.aborted) setTrace(next);
      })
      .catch(() => {
        if (!controller.signal.aborted) setTrace(null);
      });
    return () => controller.abort();
  }, [scope, fn.id, fn.name, fn.filePath]);

  const external = trace?.external ?? 0;
  const indirect = trace?.indirect ?? 0;
  const exported =
    trace?.definitions.some((definition) => definition.visibility === 'exported') ?? false;
  const badge = breadcrumbBadge(callerCount, external, indirect, exported);
  const hasBreadcrumbs = hasBreadcrumbDetail(
    external,
    indirect,
    trace?.exports.length ?? 0
  );

  const openPeek = async (row: SymbolBreadcrumbView) => {
    if (!scope) return;
    const file = row.callerFile || row.defFile;
    const line = row.callerLine || row.defLine || 1;
    const root = row.callerRoot || row.root;
    setPeekError(null);
    try {
      setPeek(await fetchFilePeek(scope, file, line, root));
    } catch (error) {
      setPeekError(error instanceof Error ? error.message : String(error));
    }
  };
  const runPhase = run && run.fnId === fn.id ? run.phase : null;
  const runClass =
    runPhase === 'running' || runPhase === 'revealing'
      ? 'run-active'
      : runPhase === 'done'
        ? 'run-done'
        : runPhase === 'failed'
          ? 'run-failed'
          : '';

  async function copySignature() {
    try {
      await navigator.clipboard.writeText(signature(fn));
      push('Signature copied to clipboard', 'success');
    } catch {
      push('Clipboard is unavailable in this browser', 'error');
    }
  }

  return (
    <section
      className={`relative overflow-hidden rounded-xl border border-line bg-panel ${runClass}`}
      data-run-phase={runPhase ?? undefined}
    >
      <div className="p-3 lg:p-4">
        <div className="flex flex-wrap items-center gap-1.5">
          <Badge tone="neutral" title={fn.module}>
            {moduleLabel(fn.module)}
          </Badge>
          <Badge tone="neutral">{language}</Badge>
          <Badge tone={pure ? 'ok' : 'warn'}>{pure ? 'pure' : 'side-effect'}</Badge>
          {entry ? <Badge tone="accent">entry point</Badge> : null}
          <RunStatus run={run} fn={fn} className="ml-auto" />
        </div>
        <h1 className="mt-2 break-words font-mono text-[19px] leading-7 text-ink lg:text-[22px]">
          {signature(fn)}
        </h1>
        <p className="mt-1.5 max-w-[78ch] text-[14.5px] leading-6 text-muted">
          {fn.description || 'No description in the manifest.'}
        </p>
        <div className="mt-2 flex flex-wrap items-center gap-x-4 gap-y-1 font-mono text-[12px] text-muted">
          <span className="inline-flex items-center gap-1">
            <FileCode className="h-3 w-3" aria-hidden="true" />
            {fn.filePath}:{fn.line}
          </span>
          <span className="inline-flex items-center gap-1">
            <Hash className="h-3 w-3" aria-hidden="true" />
            {fn.id}
          </span>
          <span className="inline-flex items-center gap-1">
            <ListOrdered className="h-3 w-3" aria-hidden="true" />
            {fn.steps.length} steps
          </span>
          <button
            type="button"
            data-breadcrumb-badge
            aria-expanded={hasBreadcrumbs ? open : undefined}
            title="Cross-scope callers and exports"
            onClick={() => (hasBreadcrumbs ? setOpen((value) => !value) : undefined)}
            className={`inline-flex items-center gap-1 rounded border px-1 py-0.5 font-mono text-[12px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
              hasBreadcrumbs
                ? 'border-line bg-surface/60 text-accent hover:border-accent/40'
                : 'border-transparent text-muted'
            }`}
          >
            <CornerUpLeft className="h-3 w-3" aria-hidden="true" />
            {badge}
            {hasBreadcrumbs ? (
              <ArrowUpRight className="h-3 w-3 shrink-0" aria-hidden="true" />
            ) : null}
          </button>
        </div>
        <div className="mt-3 flex flex-wrap gap-2">
          <Button variant="primary" onClick={onInvoke}>
            <Play className="h-3 w-3" aria-hidden="true" />
            Invoke
          </Button>
          <Button variant="secondary" onClick={copySignature}>
            <Copy className="h-3 w-3" aria-hidden="true" />
            Copy signature
          </Button>
          <AnnotateTargetButton
            targetKind="function"
            targetId={fn.id}
            targetName={fn.name}
            showLabel
            className="h-8 px-2.5 text-[12px]"
          />
          {assistant ? (
            <button
              type="button"
              aria-label="Ask AI about this function"
              title="Ask AI about this function"
              onClick={() =>
                assistant.mention(
                  `function-${fn.id}`,
                  `Function ${fn.name}`,
                  'the selected function'
                )
              }
              className="grid h-8 w-8 place-items-center rounded-md border border-line bg-panel text-muted transition-colors hover:border-accent/40 hover:bg-accent/10 hover:text-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
            >
              <Sparkles className="h-3.5 w-3.5" aria-hidden="true" />
            </button>
          ) : null}
        </div>
      </div>
      {open && hasBreadcrumbs ? (
        <div
          data-breadcrumb-popover
          className="absolute left-3 top-20 z-30 w-[min(620px,calc(100vw-3rem))] rounded-lg border border-line bg-panel p-2 shadow-xl"
        >
          <div className="mb-1 flex items-center gap-2">
            <span className="text-[11px] font-semibold text-ink">Cross-scope traces</span>
            <span className="font-mono text-[10px] text-faint">{fn.name}</span>
            <button
              type="button"
              aria-label="Close breadcrumbs"
              onClick={() => setOpen(false)}
              className="ml-auto rounded p-0.5 text-faint hover:text-ink focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50"
            >
              <X className="h-3 w-3" aria-hidden="true" />
            </button>
          </div>
          {trace?.untrusted ? (
            <p className="mb-1 rounded border border-warn/40 bg-warn/10 px-1.5 py-0.5 text-[10px] text-warn">
              Untrusted boundary reached: trace the highest-risk caller before judging exploitability.
            </p>
          ) : null}
          <ul className="max-h-64 space-y-0.5 overflow-y-auto overscroll-contain">
            {(trace?.exports ?? []).map((row, index) => (
              <li key={`export-${index}`}>
                <button
                  type="button"
                  onClick={() => void openPeek(row)}
                  className="w-full rounded px-1.5 py-1 text-left transition-colors hover:bg-raised/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                >
                  <span className="font-mono text-[10px] text-accent">
                    {row.callerFile || row.defFile}
                  </span>
                  <span className="ml-1.5 text-[10px] text-faint">export</span>
                  <span className="ml-1.5 text-[10px] text-muted">
                    {row.detail || row.visibility}
                  </span>
                </button>
              </li>
            ))}
            {(trace?.callers ?? []).map((row, index) => (
              <li key={`caller-${index}`}>
                <button
                  type="button"
                  onClick={() => void openPeek(row)}
                  className="w-full rounded px-1.5 py-1 text-left transition-colors hover:bg-raised/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                >
                  <span className="font-mono text-[10px] text-accent">
                    {row.callerFile}:{row.callerLine}
                  </span>
                  <span className="ml-1.5 text-[10.5px] text-ink">
                    {row.callerName || row.kind}
                  </span>
                  {row.untrustedBoundary ? (
                    <span className="ml-1.5 rounded border border-warn/40 bg-warn/10 px-1 py-px font-mono text-[8.5px] uppercase text-warn">
                      {row.boundaryKind || 'untrusted'}
                    </span>
                  ) : null}
                  {row.preview ? (
                    <span className="mt-0.5 block truncate font-mono text-[9.5px] text-faint">
                      {row.preview}
                    </span>
                  ) : null}
                </button>
              </li>
            ))}
          </ul>
        </div>
      ) : null}
      {peek || peekError ? (
        <div
          role="dialog"
          aria-label="Source peek"
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4"
        >
          <div className="flex max-h-[82vh] w-[min(940px,96vw)] flex-col overflow-hidden rounded-lg border border-line bg-panel">
            <header className="flex items-center gap-2 border-b border-line px-3 py-2">
              <span className="min-w-0 flex-1 truncate font-mono text-[11px] text-muted">
                {peek ? `${peek.path}:${peek.line}` : 'Source peek'}
              </span>
              <button
                type="button"
                aria-label="Close source peek"
                onClick={() => {
                  setPeek(null);
                  setPeekError(null);
                }}
                className="rounded p-0.5 text-faint hover:text-ink focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent/50"
              >
                <X className="h-3.5 w-3.5" aria-hidden="true" />
              </button>
            </header>
            {peekError ? (
              <p className="p-3 text-[12px] text-err">{peekError}</p>
            ) : (
              <pre className="max-h-[70vh] overflow-auto whitespace-pre p-2 font-mono text-[10.5px] leading-4 text-muted">
                {(peek?.text ?? '').split('\n').map((line, index) => (
                  <div
                    key={index}
                    className={
                      peek && index + 1 === peek.line
                        ? 'rounded bg-accent/15 text-ink'
                        : undefined
                    }
                  >
                    {line || ' '}
                  </div>
                ))}
              </pre>
            )}
          </div>
        </div>
      ) : null}
    </section>
  );
}
