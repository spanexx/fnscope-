import React from 'react';
import { Lock } from 'lucide-react';

export const panelClass = 'rounded-lg border border-line bg-surface';
export const inputClass =
  'w-full rounded-md border border-line bg-panel px-2 py-1 text-[12px] text-ink outline-none placeholder:text-faint focus:border-accent/60 focus:ring-1 focus:ring-accent/30';
export const buttonClass =
  'inline-flex items-center gap-1.5 rounded-md border border-line bg-panel px-2.5 py-1.5 text-[12px] font-medium text-ink transition-colors hover:border-line-strong hover:bg-raised focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40 disabled:cursor-default disabled:opacity-45';
export const accentButtonClass =
  'inline-flex items-center gap-1.5 rounded-md border border-accent/50 bg-accent px-3 py-1.5 text-[12px] font-semibold text-accent-ink transition-colors hover:brightness-105 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40 disabled:cursor-default disabled:opacity-45';

const METHOD_TONES: Record<string, string> = {
  GET: 'border-ok/35 bg-ok/15 text-ok',
  POST: 'border-warn/40 bg-warn/15 text-warn',
  PUT: 'border-[#7c5cff]/40 bg-[#7c5cff]/15 text-[#7c5cff] dark:text-[#b7a4ff]',
  PATCH: 'border-[#0f8c8c]/40 bg-[#0f8c8c]/15 text-[#0f8c8c] dark:text-[#6fd6d6]',
  DELETE: 'border-err/40 bg-err/15 text-err',
  HEAD: 'border-line-strong bg-raised text-muted',
  OPTIONS: 'border-line-strong bg-raised text-muted',
};

export function MethodBadge({ method, tone }: { method: string; tone?: 'normal' | 'done' | 'failed' | 'skipped' }) {
  const upper = (method || 'GET').toUpperCase();
  const base = METHOD_TONES[upper] ?? 'border-line-strong bg-raised text-muted';
  if (tone === 'failed') {
    return (
      <span className="inline-flex min-w-[52px] items-center justify-center rounded border border-err/50 bg-err px-1.5 py-0.5 font-mono text-[10px] font-bold tracking-wide text-white">
        {upper}
      </span>
    );
  }
  if (tone === 'skipped') {
    return (
      <span className="inline-flex min-w-[52px] items-center justify-center rounded border border-line-strong bg-raised px-1.5 py-0.5 font-mono text-[10px] font-bold tracking-wide text-faint">
        {upper}
      </span>
    );
  }
  return (
    <span className={`inline-flex min-w-[52px] items-center justify-center rounded border px-1.5 py-0.5 font-mono text-[10px] font-bold tracking-wide ${base}`}>
      {upper}
    </span>
  );
}

export function AuthLock({ title }: { title?: string }) {
  return (
    <Lock
      className="h-3 w-3 shrink-0 text-faint"
      aria-label={title ?? 'Requires auth'}
      title={title ?? 'Requires auth'}
    />
  );
}

export function formatMs(value: number | null | undefined): string {
  if (value === null || value === undefined || Number.isNaN(value)) return '—';
  if (value >= 1000) return `${(value / 1000).toFixed(2)}s`;
  return `${value < 10 ? value.toFixed(1) : Math.round(value)} ms`;
}

export function formatNumber(value: number | null | undefined): string {
  if (value === null || value === undefined || Number.isNaN(value)) return '0';
  return value.toLocaleString('en-US');
}

export function statusTone(status: number | null | undefined, ok?: boolean): string {
  if (status === null || status === undefined) {
    return ok ? 'border-ok/40 bg-ok/15 text-ok' : 'border-err/40 bg-err/15 text-err';
  }
  if (status >= 200 && status < 300) return 'border-ok/40 bg-ok/15 text-ok';
  if (status >= 300 && status < 400) return 'border-[#0f8c8c]/40 bg-[#0f8c8c]/15 text-[#0f8c8c]';
  if (status >= 400 && status < 500) return 'border-warn/40 bg-warn/15 text-warn';
  return 'border-err/40 bg-err/15 text-err';
}

export function prettyBody(response: { bodyJson?: unknown; body?: string } | null | undefined): string {
  if (!response) return '';
  if (response.bodyJson !== null && response.bodyJson !== undefined) {
    return JSON.stringify(response.bodyJson, null, 2);
  }
  return response.body ?? '';
}

export function StatusPill({ status, statusText, ok }: { status: number | null | undefined; statusText?: string; ok?: boolean }) {
  const label =
    status === null || status === undefined
      ? ok
        ? 'OK'
        : 'ERROR'
      : `${status}${statusText ? ` ${statusText}` : ''}`;
  return (
    <span className={`inline-flex items-center rounded-full border px-2.5 py-1 text-[11.5px] font-semibold ${statusTone(status, ok)}`}>
      {label}
    </span>
  );
}

export function EmptyHint({ children }: { children: React.ReactNode }) {
  return <p className="px-1 py-6 text-center text-[12px] leading-5 text-faint">{children}</p>;
}
