import React, { useState } from 'react';
import { CheckCircle2, CircleAlert, Clock3, Copy, FileJson, Terminal } from 'lucide-react';
import type { ApiRequestSpec, HttpOutcome } from './types';
import { EmptyHint, IconAction, StatusPill, formatMs, formatNumber, prettyBody } from './ui';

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
      if (header.enabled && header.key.trim()) parts.push(`-H '${header.key}: ${header.value}'`);
    }
    if (spec.body.trim()) parts.push(`-d '${spec.body.replace(/'/g, "'\\''")}'`);
  }
  return parts.join(' \\\n  ');
}

/** Response viewer with body, headers, trace and curl tabs shared by sends and steps. */
export default function ResponseView({ outcome, requestSpec, authName, compact }: Props) {
  const [tab, setTab] = useState<Tab>('Body');
  const [copied, setCopied] = useState(false);
  if (!outcome) {
    return (
      <div className="flex flex-1 items-center justify-center p-5">
        <div className="flex max-w-[210px] flex-col items-center gap-2 text-center">
          <span className="grid h-9 w-9 place-items-center rounded-[10px] border border-line/50 bg-surface/60 text-faint">
            <FileJson className="h-4 w-4" aria-hidden="true" />
          </span>
          <EmptyHint>Send the request to see the response here.</EmptyHint>
        </div>
      </div>
    );
  }
  const bodyText = prettyBody(outcome);
  const curl = buildCurl(outcome, requestSpec);
  const traceRows: Array<{ label: string; detail: string; tone: 'ok' | 'bad' | 'muted' }> = [
    { label: 'Resolve variables', detail: 'Replaced {{tokens}} from the variable map', tone: 'ok' },
    { label: 'Inject auth', detail: authName ? `Applied profile “${authName}” server-side` : 'No auth profile on this request', tone: authName ? 'ok' : 'muted' },
    { label: `${outcome.method} ${outcome.url}`, detail: 'Request sent by the fnscope server', tone: 'ok' },
    { label: outcome.ok ? `Response ${outcome.status ?? ''} ${outcome.statusText}`.trim() : 'Transport error', detail: outcome.ok ? `${formatMs(outcome.durationMs)} · ${formatNumber(outcome.sizeBytes)} B` : outcome.error ?? 'No response', tone: outcome.ok ? 'ok' : 'bad' },
  ];
  return (
    <div className="api-enter flex min-h-0 flex-1 flex-col" data-response-panel>
      <div className="flex shrink-0 flex-wrap items-center gap-1.5 px-3 pt-3">
        <StatusPill status={outcome.status} statusText={outcome.statusText} ok={outcome.ok} />
        <span className="api-pill inline-flex items-center gap-1 px-2.5 py-1 font-mono text-[10.5px] text-muted">
          <Clock3 className="h-3 w-3" aria-hidden="true" />{formatMs(outcome.durationMs)}
        </span>
        <span className="api-pill inline-flex items-center px-2.5 py-1 font-mono text-[10.5px] text-muted">{formatNumber(outcome.sizeBytes)} B</span>
      </div>
      <div className="mt-1.5 flex shrink-0 items-center gap-4 border-b border-line px-3">
        {TABS.map((item) => (
          <button
            key={item}
            type="button"
            onClick={() => setTab(item)}
            className="api-tab api-tab-text"
            data-active={tab === item ? 'true' : 'false'}
          >
            {item}
            {item === 'Trace' && outcome.ok ? <span className="ml-1.5 inline-block h-1.5 w-1.5 rounded-full bg-accent align-middle" /> : null}
          </button>
        ))}
      </div>
      <div className={`min-h-0 flex-1 overflow-auto ${compact ? 'max-h-[260px] p-2.5' : 'p-3'}`}>
        {tab === 'Body' ? (
          outcome.ok ? (
            <pre className="api-code whitespace-pre-wrap break-words p-3 font-mono text-[11.5px] leading-5 text-ink" data-response-body>{bodyText || '(empty body)'}</pre>
          ) : (
            <div className="api-result-in api-banner-error p-3 text-[12px]" data-response-error>{outcome.error ?? 'Request failed before a response arrived.'}</div>
          )
        ) : null}
        {tab === 'Headers' && (outcome.headers.length ? (
          <table className="w-full border-collapse font-mono text-[11px]">
            <tbody>
              {outcome.headers.map((header, index) => (
                <tr key={`${header.key}-${index}`} className="border-b border-line/30 align-top">
                  <td className="w-[40%] py-2 pr-3 text-muted">{header.key}</td>
                  <td className="break-all py-2 text-ink">{header.value}</td>
                </tr>
              ))}
            </tbody>
          </table>
        ) : <EmptyHint>No response headers.</EmptyHint>)}
        {tab === 'Trace' ? (
          <ol className="api-trace flex flex-col gap-2.5" data-response-trace>
            {traceRows.map((row, index) => (
              <li key={row.label} className="api-enter flex items-start gap-2.5" style={{ animationDelay: `${index * 55}ms` }}>
                {row.tone === 'ok' ? <CheckCircle2 className="mt-0.5 h-3.5 w-3.5 shrink-0 text-ok" aria-hidden="true" /> : row.tone === 'bad' ? <CircleAlert className="mt-0.5 h-3.5 w-3.5 shrink-0 text-err" aria-hidden="true" /> : <span className="mt-[6px] h-1.5 w-1.5 shrink-0 rounded-full bg-faint" />}
                <div className="min-w-0">
                  <p className="break-all text-[12px] font-medium text-ink"><span className="mr-1.5 font-mono text-[10px] text-faint">{index + 1}</span>{row.label}</p>
                  <p className="break-words text-[11px] text-muted">{row.detail}</p>
                </div>
              </li>
            ))}
          </ol>
        ) : null}
        {tab === 'Code' ? (
          <div className="relative">
            <div className="absolute right-2 top-2">
              <IconAction
                label={copied ? 'Copied curl' : 'Copy curl'}
                size="sm"
                variant="ghost"
                onClick={() => {
                  void navigator.clipboard?.writeText(curl);
                  setCopied(true);
                  window.setTimeout(() => setCopied(false), 1200);
                }}
              >
                {copied ? <CheckCircle2 className="h-3.5 w-3.5 text-ok" aria-hidden="true" /> : <Copy className="h-3.5 w-3.5" aria-hidden="true" />}
              </IconAction>
            </div>
            <pre className="api-code overflow-x-auto p-3 font-mono text-[11px] leading-5 text-ink">{curl}</pre>
          </div>
        ) : null}
      </div>
      {!compact && outcome.ok ? (
        <div className="api-divider flex shrink-0 items-center gap-2 px-3 py-1.5 text-[10px] text-faint">
          <Terminal className="h-3 w-3" aria-hidden="true" />
          <span>live response · {outcome.method}</span>
          <FileJson className="ml-auto h-3 w-3" aria-hidden="true" />
          {outcome.bodyJson !== null && outcome.bodyJson !== undefined ? 'JSON parsed' : 'text body'}
        </div>
      ) : null}
    </div>
  );
}
