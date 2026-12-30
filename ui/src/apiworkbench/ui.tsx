import React, { useCallback, useEffect, useRef, useState } from 'react';
import { ChevronDown, ChevronUp, Lock } from 'lucide-react';
import { apiRailScrollEdges } from './railScroll';

export const panelClass = 'rounded-lg border border-line bg-surface';
export const inputClass =
  'w-full rounded-md border border-line bg-panel px-2 py-1 text-[12px] text-ink outline-none placeholder:text-faint focus:border-accent/60 focus:ring-1 focus:ring-accent/30';
export const buttonClass =
  'inline-flex items-center gap-1.5 rounded-md border border-line bg-panel px-2.5 py-1.5 text-[12px] font-medium text-ink transition-colors hover:border-line-strong hover:bg-raised focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40 disabled:cursor-default disabled:opacity-45';
export const accentButtonClass =
  'inline-flex items-center gap-1.5 rounded-md border border-accent/50 bg-accent px-3 py-1.5 text-[12px] font-semibold text-accent-ink transition-colors hover:brightness-105 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40 disabled:cursor-default disabled:opacity-45';

const METHOD_TONES: Record<string, string> = {
  GET: 'border-ok bg-ok text-white',
  POST: 'border-warn bg-warn text-white',
  PUT: 'border-[#7c5cff] bg-[#7c5cff] text-white',
  PATCH: 'border-[#0f8c8c] bg-[#0f8c8c] text-white',
  DELETE: 'border-err bg-err text-white',
  HEAD: 'border-line-strong bg-raised text-muted',
  OPTIONS: 'border-line-strong bg-raised text-muted',
};

export function MethodBadge({ method, tone }: { method: string; tone?: 'normal' | 'done' | 'failed' | 'skipped' }) {
  const upper = (method || 'GET').toUpperCase();
  const base = METHOD_TONES[upper] ?? 'border-line-strong bg-raised text-muted';
  if (tone === 'failed') {
    return (
      <span className="inline-flex h-[22px] min-w-[54px] items-center justify-center rounded-[4px] border border-err bg-err px-1.5 font-mono text-[10.5px] font-bold tracking-wide text-white">
        {upper}
      </span>
    );
  }
  if (tone === 'skipped') {
    return (
      <span className="inline-flex h-[22px] min-w-[54px] items-center justify-center rounded-[4px] border border-line-strong bg-raised px-1.5 font-mono text-[10.5px] font-bold tracking-wide text-faint">
        {upper}
      </span>
    );
  }
  return (
    <span className={`inline-flex h-[22px] min-w-[54px] items-center justify-center rounded-[4px] border px-1.5 font-mono text-[10.5px] font-bold tracking-wide ${base}`}>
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

interface IconActionProps extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  label: string;
  variant?: 'default' | 'primary' | 'ghost' | 'danger';
  size?: 'md' | 'sm';
  loading?: boolean;
}

/** Icon-only action button with an accessible name and tooltip; modern, compact and tactile. */
export function IconAction({ label, variant = 'default', size = 'md', loading, className = '', children, title, ...rest }: IconActionProps) {
  const variantClass = variant === 'default' ? '' : variant;
  return (
    <button
      type="button"
      aria-label={label}
      title={title ?? label}
      className={`api-icon-btn ${variantClass} ${size === 'sm' ? 'sm' : ''} ${className}`}
      {...rest}
    >
      {loading ? <span className="h-3.5 w-3.5 animate-spin rounded-full border-2 border-current border-t-transparent" aria-hidden="true" /> : children}
    </button>
  );
}

export const fieldClass = 'api-field';
export const cardClass = 'api-card';

interface RailScrollProps {
  children: React.ReactNode;
  /** Tailwind max-height class keeping the section bounded in the rail. */
  maxHeightClass?: string;
  className?: string;
  dataRailScroll?: string;
}

/**
 * Bounded API-rail scroller: hidden scrollbar plus a short animated edge arrow
 * whenever more rows exist above or below the visible window.
 */
export function RailScroll({
  children,
  maxHeightClass = '',
  className = '',
  dataRailScroll = 'section',
}: RailScrollProps) {
  const ref = useRef<HTMLDivElement | null>(null);
  const [edges, setEdges] = useState({ up: false, down: false });

  const update = useCallback(() => {
    const el = ref.current;
    if (!el) return;
    const next = apiRailScrollEdges(el.scrollTop, el.clientHeight, el.scrollHeight);
    setEdges((prev) => (prev.up === next.up && prev.down === next.down ? prev : next));
  }, []);

  useEffect(() => {
    const el = ref.current;
    if (!el) return undefined;
    update();
    el.addEventListener('scroll', update, { passive: true });
    window.addEventListener('resize', update);
    const observer =
      typeof ResizeObserver !== 'undefined' ? new ResizeObserver(update) : null;
    observer?.observe(el);
    for (const child of Array.from(el.children)) observer?.observe(child);
    const mutations =
      typeof MutationObserver !== 'undefined' ? new MutationObserver(update) : null;
    mutations?.observe(el, { childList: true, subtree: true, characterData: true });
    return () => {
      el.removeEventListener('scroll', update);
      window.removeEventListener('resize', update);
      observer?.disconnect();
      mutations?.disconnect();
    };
  }, [update]);

  return (
    <div className={`relative min-h-0 ${className}`}>
      <div
        ref={ref}
        data-api-rail-scroll={dataRailScroll}
        onScroll={update}
        className={`overflow-y-auto overscroll-contain [scrollbar-width:none] [&::-webkit-scrollbar]:hidden ${maxHeightClass}`}
      >
        {children}
      </div>
      {edges.up ? (
        <div
          data-api-rail-scroll-hint="up"
          aria-hidden="true"
          className="pointer-events-none absolute inset-x-0 top-0 flex h-5 items-start justify-center bg-gradient-to-b from-panel/95 via-panel/55 to-transparent"
        >
          <ChevronUp className="h-3 w-3 animate-bounce text-accent motion-reduce:animate-none" />
        </div>
      ) : null}
      {edges.down ? (
        <div
          data-api-rail-scroll-hint="down"
          aria-hidden="true"
          className="pointer-events-none absolute inset-x-0 bottom-0 flex h-5 items-end justify-center bg-gradient-to-t from-panel/95 via-panel/55 to-transparent"
        >
          <ChevronDown className="h-3 w-3 animate-bounce text-accent motion-reduce:animate-none" />
        </div>
      ) : null}
    </div>
  );
}
