import React, { useRef } from 'react';
import { AlertTriangle, Loader2, X } from 'lucide-react';
import Button from './Button';
import IconButton from './IconButton';
import { useFocusTrap } from '../state/useFocusTrap';

interface ConfirmDialogProps {
  open: boolean;
  title: string;
  body: React.ReactNode;
  confirmLabel: string;
  /** Destructive confirmations use the danger button tone. */
  danger?: boolean;
  busy?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}

/** Small in-app confirmation so destructive UI actions never use the browser dialog. */
export default function ConfirmDialog({
  open,
  title,
  body,
  confirmLabel,
  danger = false,
  busy = false,
  onConfirm,
  onCancel,
}: ConfirmDialogProps) {
  const dialogRef = useRef<HTMLElement>(null);
  useFocusTrap(dialogRef, open, onCancel, { initialFocus: true, restoreFocus: true });
  if (!open) return null;

  return (
    <div className="fixed inset-0 z-[75] grid place-items-center p-3 sm:p-6">
      <button
        type="button"
        className="absolute inset-0 bg-black/45"
        aria-label="Cancel confirmation"
        onClick={busy ? undefined : onCancel}
      />
      <section
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="fnscope-confirm-title"
        className="relative w-full max-w-[400px] rounded-lg border border-line-strong bg-surface p-4 shadow-2xl"
      >
        <div className="flex items-start gap-2.5">
          <span className="mt-0.5 grid h-8 w-8 shrink-0 place-items-center rounded-full bg-err/10 text-err">
            <AlertTriangle className="h-4 w-4" aria-hidden="true" />
          </span>
          <div className="min-w-0 flex-1">
            <h2 id="fnscope-confirm-title" className="text-[15px] font-medium text-ink">
              {title}
            </h2>
            <div className="mt-1 text-[12.5px] leading-5 text-muted">{body}</div>
          </div>
          <IconButton label="Close confirmation" size="sm" onClick={onCancel} disabled={busy}>
            <X className="h-3.5 w-3.5" aria-hidden="true" />
          </IconButton>
        </div>
        <div className="mt-4 flex justify-end gap-2 border-t border-line/70 pt-3">
          <Button type="button" variant="secondary" onClick={onCancel} disabled={busy}>
            Cancel
          </Button>
          <Button type="button" variant={danger ? 'danger' : 'primary'} onClick={onConfirm} disabled={busy}>
            {busy ? <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" /> : null}
            {busy ? 'Removing…' : confirmLabel}
          </Button>
        </div>
      </section>
    </div>
  );
}
