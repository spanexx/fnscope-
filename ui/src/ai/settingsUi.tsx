/**
 * Shared flat-shell primitives for the AI Settings tabs: hairline rows,
 * segmented pill controls, banners and the single sticky footer. Style values
 * come only from the existing theme tokens in `input.css`.
 */
import React from 'react';
import { AlertCircle, CheckCircle2 } from 'lucide-react';
import Button from '../components/Button';

/** Raised-control field shared by provider and watcher editors. */
export const AI_FIELD =
  'w-full rounded-md border border-line bg-raised px-3 font-mono text-[12px] text-ink placeholder:text-faint transition-colors focus-visible:border-accent/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/30 disabled:cursor-not-allowed disabled:opacity-45';

/** Standard 36px single-line input. */
export const AI_INPUT = `${AI_FIELD} h-9`;

/** Multi-line control with no resize grip. */
export const AI_TEXTAREA = `${AI_FIELD} resize-none py-2 font-sans`;

/** Sentence-case field label. */
export const AI_LABEL = 'block text-[12.5px] font-medium text-ink';

/** One-line muted helper under a label. */
export const AI_HELPER = 'text-[12px] leading-4 text-muted';

/** Quiet bordered pill button used for secondary row actions. */
export const AI_PILL_BUTTON =
  'inline-flex shrink-0 items-center gap-1.5 rounded-md border border-line bg-transparent px-2.5 py-1 text-[12px] font-medium text-muted transition-colors hover:border-line-strong hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40';

/** Tab heading: title plus one-line subtitle. */
export function TabIntro({ title, description }: { title: string; description: string }) {
  return (
    <div className="mb-4">
      <h3 className="text-[14px] font-semibold text-ink">{title}</h3>
      <p className="mt-0.5 text-[12px] text-muted">{description}</p>
    </div>
  );
}

/** Error and notice strips shared by every tab. */
export function StatusBanners({
  error,
  notice,
}: {
  error: string | null;
  notice: string | null;
}) {
  if (!error && !notice) return null;
  return (
    <div className="mb-3 space-y-2">
      {error ? (
        <div
          role="alert"
          className="flex items-start gap-2 rounded-md border border-err/35 bg-err/10 px-3 py-2 text-[12px] leading-5 text-ink"
        >
          <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-err" aria-hidden="true" />
          <span className="whitespace-pre-wrap">{error}</span>
        </div>
      ) : null}
      {notice ? (
        <div className="flex items-start gap-2 rounded-md border border-ok/35 bg-ok/10 px-3 py-2 text-[12px] leading-5 text-ink">
          <CheckCircle2 className="mt-0.5 h-3.5 w-3.5 shrink-0 text-ok" aria-hidden="true" />
          <span>{notice}</span>
        </div>
      ) : null}
    </div>
  );
}

export interface SegmentedOption<T extends string> {
  value: T;
  label: string;
  title?: string;
  disabled?: boolean;
}

/** Compact segmented pill control with one solid-accent active segment. */
export function Segmented<T extends string>({
  value,
  options,
  onChange,
  disabled = false,
  ariaLabel,
  semantic = 'pressed',
  className = '',
}: {
  value: T;
  options: ReadonlyArray<SegmentedOption<T>>;
  onChange: (value: T) => void;
  disabled?: boolean;
  ariaLabel?: string;
  /** `pressed` for mode toggles, `radio` for mutually exclusive choices. */
  semantic?: 'pressed' | 'radio';
  className?: string;
}) {
  return (
    <div
      role={semantic === 'radio' ? 'radiogroup' : 'group'}
      aria-label={ariaLabel}
      className={`inline-flex flex-wrap items-center gap-0.5 rounded-lg border border-line/70 bg-raised p-0.5 ${className}`}
    >
      {options.map((option) => {
        const active = option.value === value;
        return (
          <button
            key={option.value}
            type="button"
            role={semantic === 'radio' ? 'radio' : undefined}
            aria-checked={semantic === 'radio' ? active : undefined}
            aria-pressed={semantic === 'radio' ? undefined : active}
            title={option.title}
            disabled={disabled || option.disabled}
            onClick={() => onChange(option.value)}
            className={`rounded-md px-2.5 py-1 text-[12px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40 ${
              active
                ? 'bg-accent font-medium text-accent-ink shadow-sm'
                : 'text-muted hover:bg-panel hover:text-ink'
            }`}
          >
            {option.label}
          </button>
        );
      })}
    </div>
  );
}

/** Single sticky footer: left revert/cancel + dirty state, right primary actions. */
export function SettingsFooter({
  leftLabel,
  onLeft,
  leftDisabled = false,
  dirty = false,
  busy = false,
  children,
}: {
  leftLabel: string;
  onLeft: () => void;
  leftDisabled?: boolean;
  dirty?: boolean;
  busy?: boolean;
  children: React.ReactNode;
}) {
  return (
    <footer className="flex shrink-0 items-center justify-between gap-3 border-t border-line bg-bg/70 px-5 py-3">
      <div className="flex min-w-0 items-center gap-2">
        <Button
          type="button"
          variant="ghost"
          size="sm"
          onClick={onLeft}
          disabled={busy || leftDisabled}
        >
          {leftLabel}
        </Button>
        {dirty ? (
          <span className="inline-flex items-center gap-1.5 whitespace-nowrap text-[11.5px] text-muted">
            <span className="h-1.5 w-1.5 rounded-full bg-accent" aria-hidden="true" />
            Unsaved changes
          </span>
        ) : null}
      </div>
      <div className="flex shrink-0 items-center gap-2">{children}</div>
    </footer>
  );
}

/** Compact switch used for presence-aware and similar boolean options. */
export function Switch({
  checked,
  onChange,
  disabled = false,
  label,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  disabled?: boolean;
  label: string;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={`relative h-5 w-9 shrink-0 rounded-full border transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:opacity-40 ${
        checked ? 'border-accent bg-accent' : 'border-line bg-raised'
      }`}
    >
      <span
        aria-hidden="true"
        className={`absolute top-1/2 h-3.5 w-3.5 -translate-y-1/2 rounded-full transition-all ${
          checked ? 'left-[18px] bg-accent-ink' : 'left-0.5 bg-faint'
        }`}
      />
    </button>
  );
}
