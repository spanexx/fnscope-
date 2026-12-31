import React, { useEffect, useMemo, useRef, useState } from 'react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import {
  Check,
  ChevronRight,
  ChevronsUpDown,
  Circle,
  ExternalLink,
  Loader2,
  MoreHorizontal,
  ShieldAlert,
  Terminal,
  X,
  XCircle,
} from 'lucide-react';
import OperatorMark from '../components/OperatorMark';
import { useToast } from '../components/Toast';
import { ShellOutputBlock, ShellRunningPill } from './ShellLiveTail';
import {
  normalizeToolVerb,
  summarizeGroup,
  formatDuration,
  shouldShowThoughtDuration,
  elapsedRowLabel,
  splitFilePath,
  fileTypeBadge,
  isNewFileChange,
  parseUnifiedDiff,
  parseSearchRun,
  parseShellRun,
  parseTestOutput,
  isTestCommand,
  testValueSegments,
  type DiffSegment,
  type SearchRun,
  type ShellRunView,
  type TestOutputModel,
  type TestRow,
} from './streamFormat';
import {
  scopeEventSteps,
  scopeGroups,
  type ScopeEventStep,
  type ScopeFileChange,
} from './agentEvents';
import { terminalChipData, type ActionChipStatus } from './actions';
import { OrchestratorToolCard } from './OrchestratorCards';
import type { ExecutionScopeMeta } from './scopes';
import type { Turn } from './AssistantProvider';

export interface AssistantScopeStreamProps {
  turn: Turn;
  meta: ExecutionScopeMeta;
  nowMs: number;
  onReplyPermission(
    scopeId: string,
    callId: string,
    reply: 'once' | 'always' | 'reject',
    feedback?: string
  ): Promise<void>;
  onShowTerminal(sessionId: string): void;
}

const ACTION_STATUS: Record<ActionChipStatus, string> = {
  queued: 'Queued',
  running: 'Running',
  done: 'Done',
  failed: 'Failed',
  'confirmation-required': 'Needs approval',
  cancelled: 'Cancelled',
};

/** Renders a working/failed/approval marker; routine completed rows stay quiet. */
function RowMark({
  state,
  className = '',
}: {
  state: ScopeEventStep['state'];
  className?: string;
}) {
  if (state === 'working') {
    return (
      <Loader2
        className={`h-3 w-3 shrink-0 animate-spin text-accent motion-reduce:animate-none ${className}`}
        aria-hidden="true"
      />
    );
  }
  if (state === 'failed') {
    return <XCircle className={`h-3 w-3 shrink-0 text-err ${className}`} aria-hidden="true" />;
  }
  if (state === 'approval') {
    return (
      <ShieldAlert className={`h-3 w-3 shrink-0 text-warn ${className}`} aria-hidden="true" />
    );
  }
  if (state === 'queued') {
    return <Circle className={`h-2.5 w-2.5 shrink-0 text-faint ${className}`} aria-hidden="true" />;
  }
  return null;
}

/** Fixed-width right-aligned tabular duration slot. */
function DurationSlot({ text }: { text: string }) {
  return (
    <span className="ml-auto w-10 shrink-0 text-right font-mono text-[11px] tabular-nums text-faint">
      {text}
    </span>
  );
}

/** Quiet Thought row: hairline left edge, muted label, no routine checkmark. */
function ThoughtRow({ step, nowMs }: { step: ScopeEventStep; nowMs: number }) {
  const working = step.state === 'working';
  const hasBody = Boolean(step.detail && step.detail.trim());
  const headline = step.summary || (step.detail ?? '').split(/\r?\n/).find((line) => line.trim()) || '';
  const elapsed = elapsedRowLabel(step, nowMs);
  const showDuration = working || shouldShowThoughtDuration(step.durationMs, false);
  const summaryInner = (
    <>
      {working ? (
        <Loader2
          className="h-3 w-3 shrink-0 animate-spin text-accent motion-reduce:animate-none"
          aria-hidden="true"
        />
      ) : null}
      <span className="shrink-0 text-[12px] font-medium text-muted">Thought</span>
      {headline ? (
        <span
          data-thought-summary={step.summary ? 'true' : undefined}
          title={step.summary || headline}
          className="min-w-0 flex-1 truncate text-[12.5px] leading-5 text-ink/90"
        >
          {headline}
        </span>
      ) : (
        <span className="min-w-0 flex-1" />
      )}
      <DurationSlot text={showDuration ? elapsed : ''} />
    </>
  );
  return (
    <li
      data-agent-event={step.kind}
      data-event-state={step.state}
      className={`py-0.5 pl-1 ${
        working ? 'border-l-2 border-accent/70' : 'border-l-2 border-line/50'
      }`}
    >
      {hasBody ? (
        <details open={working} className="min-w-0 pl-2.5">
          <summary className="flex min-w-0 cursor-pointer list-none items-center gap-2 py-1 [&::-webkit-details-marker]:hidden">
            {summaryInner}
          </summary>
          <div
            data-thought-scroll={working ? 'working' : undefined}
            className="mt-0.5 max-h-80 overflow-y-auto overscroll-contain pb-1"
          >
            <p
              data-thought-text={working ? 'streaming' : 'frozen'}
              className="min-w-0 whitespace-pre-wrap break-words text-[12.5px] leading-[1.55] text-muted"
            >
              {step.detail}
            </p>
          </div>
        </details>
      ) : (
        <div className="flex min-w-0 items-center gap-2 py-1 pl-2.5">{summaryInner}</div>
      )}
    </li>
  );
}

/** One parsed search hit row under a Grep row. */
function SearchHits({ run }: { run: SearchRun }) {
  const [showAll, setShowAll] = useState(false);
  const limit = 12;
  const hits = showAll ? run.matches : run.matches.slice(0, limit);
  if (!run.matches.length) return null;
  return (
    <ul data-search-hits className="mt-1 space-y-0.5 pl-1 font-mono text-[11.5px] leading-[1.55]">
      {hits.map((hit, index) => (
        <li key={`${hit.path}:${hit.line}:${index}`} className="flex min-w-0 items-baseline gap-2">
          <span className="min-w-0 max-w-[55%] shrink-0 truncate text-faint" title={hit.path}>
            {hit.path}
            <span className="text-faint/60">:</span>
            <span className="text-accent">{hit.line}</span>
          </span>
          <span className="min-w-0 flex-1 break-words text-muted">{hit.text}</span>
        </li>
      ))}
      {run.matches.length > limit && !showAll ? (
        <li>
          <button
            type="button"
            onClick={() => setShowAll(true)}
            className="text-[11px] text-muted underline-offset-2 hover:text-ink hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            Show {run.matches.length - limit} more matches
          </button>
        </li>
      ) : null}
    </ul>
  );
}
/** Grep row: muted verb, dim scope, monospace pattern, neutral match pill. */
function SearchRow({
  step,
  run,
  nowMs,
}: {
  step: ScopeEventStep;
  run: SearchRun;
  nowMs: number;
}) {
  const [open, setOpen] = useState(run.matches.length > 0 && run.matches.length <= 8);
  const elapsed = elapsedRowLabel(step, nowMs);
  const duration = step.state === 'working' ? 'Running…' : elapsed;
  const scope = run.scope && run.scope !== '.' ? run.scope : '';
  const canOpen = run.matches.length > 0;
  const main = (
    <>
      <RowMark state={step.state} />
      <span className="shrink-0 text-[12.5px] font-medium text-muted">Grep</span>
      {scope || run.glob ? (
        <span className="shrink-0 font-mono text-[11.5px] text-faint">
          {scope}
          {scope && run.glob ? ' \u00b7 ' : ''}
          {run.glob}
        </span>
      ) : null}
      <span className="min-w-0 flex-1 break-words font-mono text-[12px] text-ink">
        {run.pattern || normalizeToolVerb(step.label).target}
      </span>
      {run.count > 0 ? (
        <span
          data-search-count={run.count}
          className="shrink-0 rounded-full border border-line bg-raised/70 px-2 py-0.5 font-mono text-[10.5px] tabular-nums text-muted"
        >
          {run.count} match{run.count === 1 ? '' : 'es'}
        </span>
      ) : null}
      <DurationSlot text={duration} />
    </>
  );
  return (
    <li
      data-agent-event={step.kind}
      data-event-state={step.state}
      data-search-row
      className="py-0.5"
    >
      {canOpen ? (
        <button
          type="button"
          aria-expanded={open}
          onClick={() => setOpen((current) => !current)}
          className="flex w-full min-w-0 items-baseline gap-2 rounded px-1 text-left transition-colors hover:bg-raised/30 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40"
        >
          {main}
        </button>
      ) : (
        <div className="flex min-w-0 items-baseline gap-2 px-1">{main}</div>
      )}
      {open && canOpen ? (
        <div className="pl-5">
          <SearchHits run={run} />
        </div>
      ) : null}
    </li>
  );
}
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
function FileEditCard({ steps }: { steps: ScopeEventStep[] }) {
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

function TestRowView({ row }: { row: TestRow }) {
  if (row.status === 'passed') {
    return (
      <div
        data-test-row="passed"
        className="flex items-center gap-2 px-3 py-1.5 text-[12px]"
      >
        <Check className="h-3 w-3 shrink-0 text-ok" aria-hidden="true" />
        <span className="min-w-0 flex-1 break-words text-ok/90">{row.name}</span>
        <span className="shrink-0 font-mono text-[10.5px] tabular-nums text-faint">
          {formatDuration(row.durationMs)}
        </span>
      </div>
    );
  }
  return (
    <div
      data-test-row="failed"
      className="border-l-2 border-err bg-err/[0.07] px-3 py-2"
    >
      <div className="flex items-center gap-2 text-[12px]">
        <X className="h-3 w-3 shrink-0 text-err" aria-hidden="true" />
        <span className="min-w-0 flex-1 break-words font-medium text-ink">{row.name}</span>
        <span className="shrink-0 rounded border border-err/45 bg-err/15 px-1.5 py-px font-mono text-[9px] font-semibold tracking-[0.06em] text-err">
          FAIL
        </span>
        <span className="w-10 shrink-0 text-right font-mono text-[10.5px] tabular-nums text-faint">
          {formatDuration(row.durationMs)}
        </span>
      </div>
      <div className="mt-1 space-y-0.5 pl-5 font-mono text-[11.5px] leading-[1.55]">
        {row.expected !== undefined ? (
          <p data-test-expected className="break-words text-muted">
            <span className="text-faint">expected: </span>
            {testValueSegments(row.expected).map((segment, index) => (
              <span
                key={index}
                className={
                  segment.tone === 'err'
                    ? 'rounded-[2px] bg-err/30 px-0.5 text-err'
                    : segment.tone === 'ok'
                      ? 'text-ok'
                      : ''
                }
              >
                {segment.text}
              </span>
            ))}
          </p>
        ) : null}
        {row.received !== undefined ? (
          <p data-test-received className="break-words text-muted">
            <span className="text-faint">received: </span>
            {testValueSegments(row.received).map((segment, index) => (
              <span
                key={index}
                className={
                  segment.tone === 'err'
                    ? 'rounded-[2px] bg-err/30 px-0.5 text-err'
                    : segment.tone === 'ok'
                      ? 'text-ok'
                      : ''
                }
              >
                {segment.text}
              </span>
            ))}
          </p>
        ) : null}
        {row.details
          .filter(
            (line) =>
              !/^expected:/i.test(line) && !/^received:/i.test(line)
          )
          .map((line, index) => (
            <p key={index} className="break-words text-muted">
              {line}
            </p>
          ))}
      </div>
    </div>
  );
}
/** Test-runner card: thin border, pass/fail pills, collapsed wrapper, failure block. */
function TestCard({
  step,
  view,
  model,
  nowMs,
}: {
  step: ScopeEventStep;
  view: ShellRunView;
  model: TestOutputModel;
  nowMs: number;
}) {
  const elapsed = elapsedRowLabel(step, nowMs);
  const duration = step.state === 'working' ? 'Running…' : elapsed;
  return (
    <li
      data-agent-event={step.kind}
      data-event-state={step.state}
      className="py-1"
    >
      <details
        open
        data-test-card={model.failed > 0 ? 'failed' : 'passed'}
        data-shell-block={step.shell?.id || 'test'}
        className="group overflow-hidden rounded-xl border border-line bg-panel/60"
      >
        <summary className="flex min-w-0 cursor-pointer list-none items-center gap-2 border-b border-line/70 px-3 py-2 [&::-webkit-details-marker]:hidden">
          <Terminal className="h-3.5 w-3.5 shrink-0 text-accent" aria-hidden="true" />
          <span className="shrink-0 text-[12px] font-medium text-muted">Shell</span>
          <span
            data-shell-command
            data-test-command
            title={view.command}
            className="min-w-0 flex-1 break-words font-mono text-[12px] text-ink"
          >
            {view.command}
          </span>
          <span
            data-test-passed
            className="shrink-0 rounded border border-ok/35 bg-ok/10 px-1.5 py-0.5 font-mono text-[10.5px] tabular-nums text-ok"
          >
            {model.passed} passed
          </span>
          {model.failed > 0 ? (
            <span
              data-test-failed
              className="shrink-0 rounded border border-err/40 bg-err/15 px-1.5 py-0.5 font-mono text-[10.5px] tabular-nums text-err"
            >
              {model.failed} failed
            </span>
          ) : null}
          <span className="w-10 shrink-0 text-right font-mono text-[11px] tabular-nums text-faint">
            {duration}
          </span>
        </summary>
        {model.wrappers.length ? (
          <details data-test-wrapper className="group/wrapper border-b border-line/60">
            <summary className="flex cursor-pointer list-none items-center gap-1.5 px-3 py-1.5 text-[11px] text-faint transition-colors hover:text-muted [&::-webkit-details-marker]:hidden">
              <ChevronRight
                className="h-3 w-3 shrink-0 transition-transform group-open/wrapper:rotate-90"
                aria-hidden="true"
              />
              PowerShell stderr wrapper collapsed {'\u00b7'} NativeCommandError (
              {model.wrappers.length} lines)
            </summary>
            <pre className="max-h-40 overflow-auto whitespace-pre-wrap break-words px-3 pb-2 font-mono text-[10.5px] leading-4 text-faint">
              {model.wrappers.join('\n')}
            </pre>
          </details>
        ) : null}
        <div className="divide-y divide-line/40">
          {model.rows.map((row, index) => (
            <TestRowView key={`${row.name}:${index}`} row={row} />
          ))}
        </div>
        {!model.rows.length && model.otherLines.length ? (
          <pre className="max-h-56 overflow-auto whitespace-pre-wrap break-words px-3 py-2 font-mono text-[11px] leading-4 text-muted">
            {model.otherLines.join('\n')}
          </pre>
        ) : null}
      </details>
    </li>
  );
}

/** Generic shell row: quiet on success, crimson Exit N + indented error on failure. */
function ShellRow({
  step,
  view,
  nowMs,
  onShowTerminal,
}: {
  step: ScopeEventStep;
  view: ShellRunView;
  nowMs: number;
  onShowTerminal(sessionId: string): void;
}) {
  const elapsed = elapsedRowLabel(step, nowMs);
  const duration = step.state === 'working' ? 'Running…' : elapsed;
  const shellId = step.shell?.id ?? '';
  const showOutput = Boolean(view.output.trim()) && (view.failed || !view.trivial);
  const exitCode = view.exitCode ?? (view.failed ? 1 : null);
  const summaryInner = (
    <>
      <RowMark state={step.state} className="translate-y-0.5" />
      <span className="shrink-0 text-[12.5px] font-medium text-muted">Shell</span>
      <span
        data-shell-command
        title={view.command}
        className="min-w-0 flex-1 break-words font-mono text-[12px] leading-5 text-ink"
      >
        {view.command}
      </span>
      {view.failed ? (
        <span
          data-shell-exit
          className="shrink-0 rounded border border-err/45 bg-err/15 px-1.5 py-0.5 font-mono text-[10px] font-semibold tabular-nums text-err"
        >
          Exit {exitCode}
        </span>
      ) : null}
      {!view.failed && view.exitCode === null ? <ShellRunningPill working={step.state === 'working'} /> : null}
      <DurationSlot text={duration} />
    </>
  );
  return (
    <li
      data-agent-event={step.kind}
      data-event-state={step.state}
      data-shell-row={view.failed ? 'failed' : 'ok'}
      className="py-0.5"
    >
      {showOutput || view.failed ? (
        <details open={view.failed} data-shell-block={shellId || 'shell'} className="group">
          <summary className="flex min-w-0 cursor-pointer list-none items-baseline gap-2 py-0.5 [&::-webkit-details-marker]:hidden">
            {summaryInner}
          </summary>
          {view.failed && view.errorLine ? (
            <p
              data-shell-error
              className="mt-0.5 break-words pl-5 font-mono text-[11.5px] leading-4 text-err"
            >
              {view.errorLine}
            </p>
          ) : null}
          <ShellOutputBlock
            working={step.state === 'working'}
            show={showOutput && (!view.failed || view.lineCount > 1)}
            command={view.command}
            output={view.output}
            onShowTerminal={onShowTerminal}
          />
        </details>
      ) : (
        <div className="flex min-w-0 items-baseline gap-2 py-0.5">{summaryInner}</div>
      )}
      {step.state === 'working' && !showOutput && !view.failed ? <ShellOutputBlock working show={false} command={view.command} output={view.output} onShowTerminal={onShowTerminal} /> : null}
      {shellId ? (
        <button
          type="button"
          onClick={() => onShowTerminal(shellId)}
          className="ml-5 mt-0.5 inline-flex items-center gap-1 rounded px-1 py-0.5 text-[10.5px] text-faint transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
        >
          <ExternalLink className="h-2.5 w-2.5" aria-hidden="true" />
          Open in terminal
        </button>
      ) : null}
    </li>
  );
}
/** Generic tool row: quiet verb, crisp target, dimmed flags, tabular duration. */
function ToolRow({
  step,
  nowMs,
  extra,
}: {
  step: ScopeEventStep;
  nowMs: number;
  extra?: React.ReactNode;
}) {
  const parts = normalizeToolVerb(step.label);
  const elapsed = elapsedRowLabel(step, nowMs);
  const duration = step.state === 'working' ? 'Running…' : elapsed;
  const output = step.output?.replace(/\r\n?/g, '\n') ?? '';
  const outputLines = output.split('\n').filter((line) => line.trim()).length;
  const showOutputToggle = Boolean(output.trim()) && (outputLines > 1 || step.state === 'failed');
  return (
    <li
      data-agent-event={step.kind}
      data-event-state={step.state}
      className="py-0.5"
    >
      <div className="flex min-w-0 items-baseline gap-2 px-1 py-0.5">
        <RowMark state={step.state} className="translate-y-0.5" />
        <span className="shrink-0 text-[12.5px] font-medium text-muted">{parts.verb}</span>
        {parts.target ? (
          <span
            className={`min-w-0 flex-1 break-all text-[12px] leading-5 text-ink ${
              parts.verb === 'Read' || parts.verb === 'Edit' || parts.verb === 'Write' || parts.verb === 'Patch'
                ? 'font-mono'
                : ''
            }`}
          >
            {parts.target}
          </span>
        ) : (
          <span className="min-w-0 flex-1" />
        )}
        {parts.flags.length ? (
          <span className="hidden shrink-0 font-mono text-[10.5px] text-faint sm:inline">
            {parts.flags.join(' ')}
          </span>
        ) : null}
        {step.simulated ? (
          <span className="shrink-0 rounded border border-warn/40 bg-warn/10 px-1 py-px font-mono text-[8.5px] font-semibold tracking-wide text-warn">
            SIM
          </span>
        ) : null}
        <DurationSlot text={duration} />
      </div>
      {step.state === 'failed' && step.detail ? (
        <p className="mt-0.5 whitespace-pre-wrap break-words pl-5 font-mono text-[11.5px] leading-4 text-err">
          {step.detail}
        </p>
      ) : null}
      {parts.verb === 'Read' && outputLines > 0 && !showOutputToggle ? (
        <p className="pl-5 font-mono text-[10.5px] leading-4 text-faint">
          {outputLines} line{outputLines === 1 ? '' : 's'}
        </p>
      ) : null}
      {showOutputToggle ? (
        <details
          open={step.state === 'failed' || (parts.verb === 'Read' && outputLines <= 24)}
          className="group mt-0.5 pl-5"
        >
          <summary className="flex cursor-pointer list-none select-none items-center gap-1 text-[10.5px] text-faint transition-colors hover:text-muted [&::-webkit-details-marker]:hidden">
            <ChevronRight
              className="h-2.5 w-2.5 shrink-0 transition-transform group-open:rotate-90"
              aria-hidden="true"
            />
            Output {outputLines} line{outputLines === 1 ? '' : 's'}
          </summary>
          <pre className="mt-1 max-h-48 overflow-auto whitespace-pre-wrap break-words border-l border-line/70 pl-2 font-mono text-[11px] leading-4 text-faint">
            {output}
          </pre>
        </details>
      ) : null}
      {extra}
    </li>
  );
}

function ChildScopeBlock({
  step,
  turn,
}: {
  step: ScopeEventStep;
  turn: Turn;
}) {
  if (!step.childScopeId || !turn.childScopes?.[step.childScopeId]) return null;
  return (
    <details className="mt-1.5 rounded-lg border border-line/70 bg-surface/50 px-2 py-1">
      <summary className="cursor-pointer select-none text-[10px] font-medium text-muted">
        Execute {'\u00b7'} {step.childScopeId}
      </summary>
      <ul className="mt-1 space-y-0.5">
        {scopeEventSteps(turn.childScopes[step.childScopeId]).map((child) => (
          <li
            key={child.id}
            className="min-w-0 whitespace-pre-wrap break-words font-mono text-[11px] leading-4 text-faint"
          >
            {child.label}
            {child.detail ? ` - ${child.detail}` : ''}
          </li>
        ))}
      </ul>
    </details>
  );
}

function PermissionCard({
  step,
  scopeId,
  onReplyPermission,
}: {
  step: ScopeEventStep;
  scopeId: string;
  onReplyPermission: AssistantScopeStreamProps['onReplyPermission'];
}) {
  if (step.kind !== 'PermissionAsked' || !step.callId) return null;
  return (
    <div
      data-permission-card
      className="mt-1.5 rounded-lg border border-warn/40 bg-warn/10 px-2.5 py-2"
    >
      <p className="text-[9.5px] font-semibold uppercase tracking-[0.08em] text-warn">
        Approval needed
      </p>
      {step.detail ? (
        <pre
          data-permission-preview
          className="mt-1 max-h-40 overflow-auto overscroll-contain whitespace-pre-wrap break-words rounded bg-bg/70 px-1.5 py-1 font-mono text-[11px] leading-4 text-ink"
        >
          {step.detail}
        </pre>
      ) : null}
      {step.resources?.length ? (
        <div className="mt-1 flex flex-wrap gap-1">
          {step.resources.map((resource) => (
            <span
              key={resource}
              className="min-w-0 break-all rounded border border-line bg-surface/70 px-1 py-0.5 font-mono text-[10.5px] text-muted"
            >
              {resource}
            </span>
          ))}
        </div>
      ) : null}
      <div className="mt-1.5 flex gap-1.5">
        <button
          type="button"
          onClick={() => void onReplyPermission(scopeId, step.callId as string, 'once')}
          className="rounded-md border border-accent bg-accent px-2 py-0.5 text-[10.5px] font-medium text-accent-ink hover:bg-accent/90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
        >
          Allow once
        </button>
        <button
          type="button"
          onClick={() => void onReplyPermission(scopeId, step.callId as string, 'always')}
          className="rounded-md border border-line bg-surface px-2 py-0.5 text-[10.5px] text-muted hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
        >
          Always
        </button>
        <button
          type="button"
          onClick={() => void onReplyPermission(scopeId, step.callId as string, 'reject')}
          className="rounded-md border border-line bg-surface px-2 py-0.5 text-[10.5px] text-muted hover:text-err focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
        >
          Reject
        </button>
      </div>
    </div>
  );
}

function StepRow({
  step,
  turn,
  meta,
  nowMs,
  onReplyPermission,
  onShowTerminal,
}: {
  step: ScopeEventStep;
  turn: Turn;
  meta: ExecutionScopeMeta;
  nowMs: number;
  onReplyPermission: AssistantScopeStreamProps['onReplyPermission'];
  onShowTerminal: AssistantScopeStreamProps['onShowTerminal'];
}) {
  if (step.kind === 'ThoughtStarted' || step.kind === 'ThoughtCompleted' || step.kind === 'ThoughtSummary') {
    return <ThoughtRow step={step} nowMs={nowMs} />;
  }
  const parts = normalizeToolVerb(step.label);
  const search = parseSearchRun(step);
  if (parts.verb !== 'Shell' && search) {
    return <SearchRow step={step} run={search} nowMs={nowMs} />;
  }
  if (parts.verb === 'Shell') {
    const view = parseShellRun(step);
    if (view) {
      if (isTestCommand(view.command)) {
        const model = parseTestOutput(view.output);
        if (model.recognized) {
          return <TestCard step={step} view={view} model={model} nowMs={nowMs} />;
        }
      }
      return (
        <ShellRow step={step} view={view} nowMs={nowMs} onShowTerminal={onShowTerminal} />
      );
    }
  }
  if (step.kind === 'PermissionAsked' || step.kind === 'PermissionReplied') {
    return (
      <li data-agent-event={step.kind} data-event-state={step.state} className="py-0.5">
        <div className="flex min-w-0 items-baseline gap-2 px-1">
          <RowMark state={step.state} />
          <span className="text-[12px] text-muted">
            <span className="font-medium text-ink">{parts.verb}</span>
            {parts.target ? ` ${parts.target}` : ''}
          </span>
        </div>
        <PermissionCard step={step} scopeId={meta.id} onReplyPermission={onReplyPermission} />
      </li>
    );
  }
  if (step.tool && (step.tool.startsWith('wait.') || step.tool.startsWith('agent.') || step.tool.startsWith('code.') || step.tool === 'code_run' || step.tool === 'question.ask')) return <OrchestratorToolCard step={step} />;
  return (
    <ToolRow
      step={step}
      nowMs={nowMs}
      extra={step.childScopeId ? <ChildScopeBlock step={step} turn={turn} /> : null}
    />
  );
}

interface StreamUnit {
  kind: 'step' | 'files';
  steps: ScopeEventStep[];
}

/** Collapses consecutive file-change steps into one card unit. */
function streamUnits(steps: readonly ScopeEventStep[]): StreamUnit[] {
  const units: StreamUnit[] = [];
  let index = 0;
  while (index < steps.length) {
    const step = steps[index];
    const isFile = Boolean((step.files && step.files.length) || step.file);
    if (isFile) {
      const group: ScopeEventStep[] = [];
      while (index < steps.length) {
        const candidate = steps[index];
        if (!((candidate.files && candidate.files.length) || candidate.file)) break;
        group.push(candidate);
        index += 1;
      }
      units.push({ kind: 'files', steps: group });
      continue;
    }
    units.push({ kind: 'step', steps: [step] });
    index += 1;
  }
  return units;
}

/**
 * One assistant turn's Execution Scope stream: grouped phase summaries, quiet
 * tool rows, file edit cards with token diffs, search hits, shell failures and
 * test-runner cards. Preserves single-active-spinner settlement from
 * `scopeEventSteps`.
 */
export default function AssistantScopeStream({
  turn,
  meta,
  nowMs,
  onReplyPermission,
  onShowTerminal,
}: AssistantScopeStreamProps) {
  const [collapsedGroups, setCollapsedGroups] = useState<ReadonlySet<string>>(
    () => new Set()
  );
  const sealed = meta.state === 'sealed';
  const groups = useMemo(() => scopeGroups(turn.events, sealed), [turn.events, sealed]);
  const actions = turn.actions ?? [];
  const stepsId = `scope-steps-${meta.id}`;
  const keyFor = (groupIndex: number) => `${turn.id}:${groups[groupIndex]?.id ?? groupIndex}`;
  const toggleGroup = (groupIndex: number) => {
    const key = keyFor(groupIndex);
    setCollapsedGroups((previous) => {
      const next = new Set(previous);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  };
  const allCollapsed = groups.length > 0 && groups.every((_, index) => collapsedGroups.has(keyFor(index)));

  type Unit =
    | { kind: 'message'; id: string; content: string }
    | { kind: 'group'; id: string; index: number }
    | { kind: 'body'; id: string; groupIndex: number; unit: StreamUnit };

  const units: Unit[] = [];
  groups.forEach((group, index) => {
    group.messages.forEach((message, messageIndex) => {
      units.push({ kind: 'message', id: `${group.id}-message-${messageIndex}`, content: message });
    });
    units.push({ kind: 'group', id: group.id, index });
    if (!collapsedGroups.has(keyFor(index))) {
      streamUnits(group.steps).forEach((unit, unitIndex) => {
        units.push({
          kind: 'body',
          id: `${group.id}-unit-${unitIndex}`,
          groupIndex: index,
          unit,
        });
      });
    }
  });

  return (
    <section
      data-execution-scope={meta.state}
      data-scope-id={meta.id}
      data-scope-collapsed={allCollapsed ? 'true' : 'false'}
      aria-label={`Execution scope ${meta.id}: ${meta.title}`}
      className="mb-4 min-w-0"
    >
      <ul id={stepsId} className="space-y-0.5" aria-label={`Execution scope ${meta.id} steps`}>
        {units.length
          ? units.map((unit) => {
              if (unit.kind === 'message') {
                return (
                  <li
                    key={unit.id}
                    data-agent-event="InterimMessage"
                    className="my-2.5 flex min-w-0 items-start gap-2"
                  >
                    <OperatorMark size={12} className="mt-1 shrink-0 text-accent" />
                    <div className="assistant-markdown min-w-0 break-words text-[13.5px]">
                      <ReactMarkdown remarkPlugins={[remarkGfm]}>{unit.content}</ReactMarkdown>
                    </div>
                  </li>
                );
              }
              if (unit.kind === 'group') {
                const group = groups[unit.index];
                const collapsed = collapsedGroups.has(keyFor(unit.index));
                const summary = summarizeGroup(group?.steps ?? []);
                const label = summary.text || 'Execution';
                const showDuration = summary.durationMs > 0;
                return (
                  <li key={unit.id} data-scope-group={label} className="min-w-0 pt-1">
                    <button
                      type="button"
                      onClick={() => toggleGroup(unit.index)}
                      aria-expanded={!collapsed}
                      aria-controls={stepsId}
                      title={collapsed ? 'Open work group' : 'Close work group'}
                      className="flex w-full min-w-0 items-center gap-1.5 rounded px-1 py-1 text-left transition-colors hover:bg-raised/40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40"
                    >
                      <ChevronRight
                        className={`h-3 w-3 shrink-0 text-faint transition-transform ${
                          collapsed ? '' : 'rotate-90'
                        }`}
                        aria-hidden="true"
                      />
                      <span
                        data-phase-summary
                        className="min-w-0 flex-1 truncate text-[12px] text-muted transition-colors group-hover:text-ink"
                      >
                        {summary.parts.length
                          ? summary.parts.map((part, index) => (
                              <React.Fragment key={index}>
                                {index > 0 ? (
                                  <span className="text-faint"> {'\u00b7'} </span>
                                ) : null}
                                <span
                                  data-phase-part={part.tone ?? 'muted'}
                                  className={part.tone === 'err' ? 'font-medium text-err' : ''}
                                >
                                  {part.text}
                                </span>
                              </React.Fragment>
                            ))
                          : label}
                      </span>
                      <span className="ml-auto w-10 shrink-0 text-right font-mono text-[11px] tabular-nums text-faint">
                        {showDuration ? formatDuration(summary.durationMs) : ''}
                      </span>
                    </button>
                  </li>
                );
              }
              const { unit: body } = unit;
              if (body.kind === 'files') {
                return <FileEditCard key={unit.id} steps={body.steps} />;
              }
              const step = body.steps[0];
              return (
                <StepRow
                  key={unit.id}
                  step={step}
                  turn={turn}
                  meta={meta}
                  nowMs={nowMs}
                  onReplyPermission={onReplyPermission}
                  onShowTerminal={onShowTerminal}
                />
              );
            })
          : null}

        {!turn.events?.length
          ? actions.map((chip) => {
              const terminalResult =
                chip.status === 'done' && chip.envelope.verb === 'terminal'
                  ? terminalChipData(chip.data)
                  : null;
              const terminalSession = terminalResult?.sessionId ?? null;
              const gated = chip.status === 'confirmation-required';
              const icon =
                chip.status === 'done' ? (
                  <Check className="h-3 w-3 shrink-0 text-ok" aria-hidden="true" />
                ) : chip.status === 'failed' || chip.status === 'cancelled' ? (
                  <XCircle className="h-3 w-3 shrink-0 text-err" aria-hidden="true" />
                ) : gated ? (
                  <ShieldAlert className="h-3 w-3 shrink-0 text-warn" aria-hidden="true" />
                ) : chip.status === 'running' ? (
                  <Loader2 className="h-3 w-3 shrink-0 animate-spin text-accent motion-reduce:animate-none" aria-hidden="true" />
                ) : (
                  <Circle className="h-3 w-3 shrink-0 text-faint" aria-hidden="true" />
                );
              return (
                <li
                  key={chip.id}
                  data-action-chip={chip.status}
                  className={
                    gated
                      ? 'rounded-lg border border-warn/40 bg-warn/10 px-2 py-1.5'
                      : 'px-1 py-0.5'
                  }
                >
                  <div className="flex min-w-0 items-start gap-2">
                    <span className="mt-0.5 shrink-0">{icon}</span>
                    <div className="min-w-0 flex-1">
                      <div className="flex min-w-0 flex-wrap items-center gap-x-1.5 gap-y-0.5">
                        <span className="shrink-0 text-[12px] font-medium text-ink">
                          {ACTION_STATUS[chip.status]}
                        </span>
                        <span className="shrink-0 text-[11px] text-faint">{'\u00b7'}</span>
                        <span className="min-w-0 break-words font-mono text-[10px] text-muted">
                          {chip.envelope.verb}.{chip.envelope.action}
                        </span>
                      </div>
                      {gated ? null : (
                        <p
                          className="mt-0.5 min-w-0 whitespace-pre-wrap break-words text-[11.5px] leading-4 text-faint"
                          title={[chip.error, chip.envelope.reason, chip.message]
                            .filter(Boolean)
                            .join(' \u00b7 ')}
                        >
                          {chip.message}
                        </p>
                      )}
                      {gated ? (
                        <div className="mt-1.5">
                          {chip.envelope.reason ? (
                            <p className="mb-1 break-words text-[12px] leading-4 text-muted">
                              {chip.envelope.reason}
                            </p>
                          ) : null}
                          <p className="whitespace-pre-wrap break-words rounded bg-warn/5 px-1.5 py-1 font-mono text-[12px] leading-4 text-ink">
                            {chip.preview ?? chip.message}
                          </p>
                        </div>
                      ) : null}
                      {terminalResult ? (
                        <div
                          data-terminal-result={terminalResult.status ?? 'done'}
                          className="mt-1.5 min-w-0 rounded-lg border border-line bg-bg/60 px-2 py-1.5"
                        >
                          {terminalResult.digest ? (
                            <pre
                              data-terminal-part="digest"
                              className="max-h-32 overflow-y-auto overscroll-contain whitespace-pre-wrap break-words font-mono text-[11.5px] leading-4 text-muted"
                            >
                              {terminalResult.digest}
                            </pre>
                          ) : null}
                          {terminalResult.tail ? (
                            <pre
                              data-terminal-part="tail"
                              className={`max-h-32 overflow-y-auto overscroll-contain whitespace-pre-wrap break-words font-mono text-[11.5px] leading-4 text-muted ${
                                terminalResult.digest ? 'mt-1 border-t border-line/60 pt-1' : ''
                              }`}
                            >
                              {terminalResult.tail}
                            </pre>
                          ) : null}
                          {terminalSession ? (
                            <button
                              type="button"
                              onClick={() => onShowTerminal(terminalSession)}
                              className="mt-1.5 inline-flex items-center gap-1 rounded border border-line bg-surface px-1.5 py-0.5 text-[10.5px] font-medium text-muted hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                            >
                              <Terminal className="h-2.5 w-2.5" aria-hidden="true" />
                              Show Terminal
                            </button>
                          ) : null}
                        </div>
                      ) : null}
                    </div>
                  </div>
                </li>
              );
            })
          : null}
      </ul>
      <footer
        data-scope-footer={meta.state}
        className={`mt-1.5 flex min-w-0 items-center gap-1.5 font-mono text-[9px] uppercase tracking-[0.1em] ${
          sealed ? 'text-faint' : meta.phase === 'needs-approval' ? 'text-warn' : 'text-accent'
        }`}
      >
        {sealed ? (
          <span className="h-1 w-1 shrink-0 rounded-full bg-faint" aria-hidden="true" />
        ) : meta.phase === 'needs-approval' ? (
          <ShieldAlert className="h-2.5 w-2.5 shrink-0 text-warn" aria-hidden="true" />
        ) : (
          <Loader2 className="h-2.5 w-2.5 shrink-0 animate-spin text-accent motion-reduce:animate-none" aria-hidden="true" />
        )}
        <span className="min-w-0 break-words">{meta.footer}</span>
        <span className="shrink-0 text-faint/60">{'\u00b7'}</span>
        <span className="shrink-0 normal-case">#{meta.id}</span>
      </footer>
    </section>
  );
}


