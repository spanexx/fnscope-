import React, { useRef } from 'react';
import { X } from 'lucide-react';
import IconButton from './IconButton';
import { useFocusTrap } from '../state/useFocusTrap';

interface AppModalProps {
  open: boolean;
  onClose: () => void;
  title: string;
  /** Small uppercase label above the title. */
  eyebrow?: string;
  /** One-line context under the title. */
  subtitle?: React.ReactNode;
  /** Optional icon shown in the header badge. */
  icon?: React.ReactNode;
  /** Optional footer action row. */
  footer?: React.ReactNode;
  children: React.ReactNode;
  /** Tailwind max-width class for the modal surface. */
  maxWidthClass?: string;
  /** When a modal action is in flight, ignores backdrop and Escape closes. */
  busy?: boolean;
}

/**
 * Shared modal shell used across fnscope: overlay, focus trap, header, scroll
 * body and action footer. Markdown previews and creation forms build on it.
 */
export default function AppModal({
  open,
  onClose,
  title,
  eyebrow,
  subtitle,
  icon,
  footer,
  children,
  maxWidthClass = 'max-w-[760px]',
  busy = false,
}: AppModalProps) {
  const dialogRef = useRef<HTMLElement>(null);
  const requestClose = () => {
    if (!busy) onClose();
  };
  useFocusTrap(dialogRef, open, requestClose, { initialFocus: true, restoreFocus: true });
  if (!open) return null;
  return (
    <div className="fixed inset-0 z-[90] grid place-items-center p-4 sm:p-6">
      <button
        type="button"
        className="absolute inset-0 bg-black/55 backdrop-blur-[1px]"
        aria-label={`Dismiss ${title}`}
        onClick={requestClose}
      />
      <section
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-label={title}
        className={`relative flex max-h-[calc(100dvh-2rem)] w-full ${maxWidthClass} flex-col overflow-hidden rounded-xl border border-line-strong bg-surface shadow-2xl`}
      >
        <header className="flex shrink-0 items-start justify-between gap-4 border-b border-line bg-bg px-5 py-4">
          <div className="flex min-w-0 items-start gap-3">
            {icon ? (
              <span className="mt-0.5 grid h-9 w-9 shrink-0 place-items-center rounded-lg border border-accent/30 bg-accent/10 text-accent">
                {icon}
              </span>
            ) : null}
            <div className="min-w-0">
              {eyebrow ? (
                <p className="font-mono text-[10.5px] uppercase tracking-[0.08em] text-faint">
                  {eyebrow}
                </p>
              ) : null}
              <h3 className="mt-0.5 break-words text-[16px] font-semibold text-ink">{title}</h3>
              {subtitle ? (
                <div className="mt-1 text-[12.5px] leading-5 text-muted">{subtitle}</div>
              ) : null}
            </div>
          </div>
          <IconButton label={`Close ${title}`} size="sm" onClick={requestClose} disabled={busy}>
            <X className="h-4 w-4" aria-hidden="true" />
          </IconButton>
        </header>
        <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4">{children}</div>
        {footer ? (
          <footer className="flex shrink-0 flex-wrap items-center justify-end gap-2 border-t border-line bg-bg px-5 py-3">
            {footer}
          </footer>
        ) : null}
      </section>
    </div>
  );
}
