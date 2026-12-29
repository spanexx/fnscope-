import React, { useState } from 'react';
import { CheckCircle2, CircleAlert, Clock3, Copy, FileJson, Terminal } from 'lucide-react';
import type { ApiRequestSpec, HttpOutcome } from './types';
import { EmptyHint, StatusPill, formatMs, formatNumber, prettyBody } from './ui';

interface Props {
  outcome: HttpOutcome | null;
  requestSpec?: ApiRequestSpec | null;
  authName?: string | null;
  compact?: boolean;
}

const TABS = ['Body', 'Headers', 'Trace', 'Code'] as const;
type Tab = (typeof TABS)[number];

function buildCurl(outcome: HttpOutcome, spec?: ApiRequestSpec | null): string {
  const parts = [`curl -X ${outcome.method} '${outcome.url}'`];
  if (spec) {
    for (const header of spec.headers) {
      if (header.enabled && header.key.trim()) {
        parts.push(`-H '${header.key}: ${header.value}'`);
      }
    }
    if (spec.body.trim()) {
      parts.push(`-d '${spec.body.replace(/'/g, "'\\''")}'`);
    }
  }
  return parts.join(' \\\n  ');
}

/** Response viewer with body, headers, trace and curl tabs shared by sends and steps. */
export default function ResponseView({ outcome, requestSpec, authName, compact }: Props) {
  const [tab, setTab] = useState<Tab>('Body');
  const [copied, setCopied] = useState(false);
  if (!outcome) {
    return <EmptyHint>Send the request to see the response here.</EmptyHint>;
  }
  const bodyText = prettyBody(outcome);
  const curl = buildCurl(outcome, requestSpec);
  const traceRows: Array<{ label: string; detail: string; tone: 'ok' | 'bad' | 'muted' }> = [
    { label: 'Resolve variables', detail: 'Replaced {{tokens}} from the variable map', tone: 'ok' },
    {
      label: 'Inject auth',
      detail: authName ? `Applied profile “${authName}” server-side` : 'No auth profile on this request',
      tone: authName ? 'ok' : 'muted',
    },
    { label: `${outcome.method} ${outcome.url}`, detail: 'Request sent by the fnscope server', tone: 'ok' },
    {
      label: outcome.ok ? `Response ${outcome.status ?? ''} ${outcome.statusText}`.trim() : 'Transport error',
      detail: outcome.ok ? `${formatMs(outcome.durationMs)} · ${formatNumber(outcome.sizeBytes)} B` : outcome.error ?? 'No response',
      tone: outcome.ok ? 'ok' : 'bad',
    },
  ];
  return (
    <div className="flex min-h-0 flex-col" data-response-panel>
      <div className="flex shrink-0 flex-wrap items-center gap-2 px-3 pt-3">
        <StatusPill status={outcome.status} statusText={outcome.statusText} ok={outcome.ok} />
        <span className="inline-flex items-center gap-1 rounded-full border border-line bg-panel px-2 py-0.5 font-mono text-[10.5px] text-muted">
          <Clock3 className="h-3 w-3" aria-hidden="true" />
          {formatMs(outcome.durationMs)}
        </span>
        <span className="inline-flex items-center rounded-full border border-line bg-panel px-2 py-0.5 font-mono text-[10.5px] text-muted">
          {formatNumber(outcome.sizeBytes)} B
        </span>
      </div>
      <div className="mt-2 flex shrink-0 items-center gap-3 border-b border-line px-3">
        {TABS.map((item) => (
          <button
            key={item}
            type="button"
            onClick={() => setTab(item)}
            className={`-mb-px border-b-2 px-0.5 pb-2 pt-1 text-[12px] transition-colors ${
              tab === item
                ? 'border-accent font-semibold text-ink'
                : 'border-transparent text-muted hover:text-ink'
            }`}
          >
            {item}
            {item === 'Trace' ? <span className="ml-1 inline-block h-1.5 w-1.5 rounded-full bg-accent align-middle" /> : null}
          </button>
        ))}
      </div>
      <div className={`min-h-0 flex-1 overflow-auto ${compact ? 'max-h-[220px] p-2' : 'p-3'}`}>
        {tab === 'Body' ? (
          outcome.ok ? (
            <div className="relative">
              <pre className="whitespace-pre-wrap break-words rounded-md border border-line bg-bg p-3 font-mono text-[11.5px] leading-5 text-ink" data-response-body>
                {bodyText || '(empty body)'}
              </pre>
            </div>
          ) : (
            <div className="rounded-md border border-err/40 bg-err/10 p-3 text-[12px] text-err" data-response-error>
              {outcome.error ?? 'Request failed before a response arrived.'}
            </div>
          )
        ) : null}
        {tab === 'Headers' ? (
          outcome.headers.length ? (
            <table className="w-full border-collapse font-mono text-[11px]">
              <tbody>
                {outcome.headers.map((header, index) => (
                  <tr key={`${header.key}-${index}`} className="border-b border-line/60 align-top">
                    <td className="w-[40%] py-1.5 pr-3 text-muted">{header.key}</td>
                    <td className="break-all py-1.5 text-ink">{header.value}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          ) : (
            <EmptyHint>No response headers.</EmptyHint>
          )
        ) : null}
        {tab === 'Trace' ? (
          <ol className="flex flex-col gap-2" data-response-trace>
            {traceRows.map((row, index) => (
              <li key={row.label} className="flex items-start gap-2">
                {row.tone === 'ok' ? (
                  <CheckCircle2 className="mt-0.5 h-3.5 w-3.5 shrink-0 text-ok" aria-hidden="true" />
                ) : row.tone === 'bad' ? (
                  <CircleAlert className="mt-0.5 h-3.5 w-3.5 shrink-0 text-err" aria-hidden="true" />
                ) : (
                  <span className="mt-[6px] h-1.5 w-1.5 shrink-0 rounded-full bg-faint" />
                )}
                <div className="min-w-0">
                  <p className="break-all text-[12px] font-medium text-ink">
                    <span className="mr-1.5 font-mono text-[10px] text-faint">{index + 1}</span>
                    {row.label}
                  </p>
                  <p className="break-words text-[11px] text-muted">{row.detail}</p>
                </div>
              </li>
            ))}
          </ol>
        ) : null}
        {tab === 'Code' ? (
          <div className="relative">
            <button
              type="button"
              className="absolute right-2 top-2 inline-flex items-center gap-1 rounded border border-line bg-panel px-1.5 py-0.5 text-[10px] text-muted hover:text-ink"
              onClick={() => {
                void navigator.clipboard?.writeText(curl);
                setCopied(true);
                window.setTimeout(() => setCopied(false), 1200);
              }}
            >
              {copied ? <CheckCircle2 className="h-3 w-3" /> : <Copy className="h-3 w-3" />}
              {copied ? 'Copied' : 'Copy'}
            </button>
            <pre className="overflow-x-auto rounded-md border border-line bg-bg p-3 font-mono text-[11px] leading-5 text-ink">
              {curl}
            </pre>
          </div>
        ) : null}
      </div>
      {!compact && outcome.ok ? (
        <div className="flex shrink-0 items-center gap-2 border-t border-line px-3 py-1.5 text-[10.5px] text-faint">
          <Terminal className="h-3 w-3" aria-hidden="true" />
          <span>live response · {outcome.method}</span>
          <FileJson className="ml-auto h-3 w-3" aria-hidden="true" />
          {outcome.bodyJson !== null && outcome.bodyJson !== undefined ? 'JSON parsed' : 'text body'}
        </div>
      ) : null}
    </div>
  );
}
