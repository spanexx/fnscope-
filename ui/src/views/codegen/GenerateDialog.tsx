import React, { useRef, useState } from 'react';
import { AlertTriangle, Loader2, X } from 'lucide-react';
import Badge from '../../components/Badge';
import Button from '../../components/Button';
import IconButton from '../../components/IconButton';
import { useFocusTrap } from '../../state/useFocusTrap';
import {
  isBlocked,
  planSummary,
  type GenerateAction,
  type GeneratePlan,
} from '../../blueprints/codegen';

interface GenerateDialogProps {
  /** Open when a dry-run plan exists; a null plan renders nothing. */
  plan: GeneratePlan | null;
  /** Applies the plan, then refreshes drafts, schemas and the graph. */
  onConfirm: () => Promise<void>;
  onCancel: () => void;
  /** Explicit consent to replace unmarked files; off by default. */
  overwrite: boolean;
  onOverwriteChange: (next: boolean) => void;
}

/** One action chip; blocked is the only state that must read as a warning. */
const ACTION_TONE: Record<GenerateAction, 'ok' | 'info' | 'neutral' | 'err'> = {
  created: 'ok',
  updated: 'info',
  unchanged: 'neutral',
  blocked: 'err',
};

function errorMessage(error: unknown): string {
  if (error instanceof Error) return error.message;
  return String(error);
}

/** Dry-run plan preview: stack, summary counts, per-file diff and a guarded Confirm. */
export default function GenerateDialog({ plan, onConfirm, onCancel, overwrite, onOverwriteChange }: GenerateDialogProps) {
  const dialogRef = useRef<HTMLElement>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const open = plan !== null;

  const requestClose = () => {
    if (!busy) onCancel();
  };

  useFocusTrap(dialogRef, open, requestClose, { initialFocus: true, restoreFocus: true });
  if (!plan) return null;

  const summary = planSummary(plan);
  const writable = summary.created + summary.updated;
  const stack = [plan.language, plan.framework, plan.database].filter(Boolean).join(' · ');

  const confirm = async () => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      await onConfirm();
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="fixed inset-0 z-[75] grid place-items-center p-3 sm:p-6">
      <button
        type="button"
        className="absolute inset-0 bg-black/45"
        aria-label="Close generate code"
        onClick={requestClose}
      />
      <section
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-label="Generate code"
        data-generate-dialog
        className="relative flex max-h-[calc(100dvh-1.5rem)] w-full max-w-[760px] flex-col overflow-hidden rounded-lg border border-line-strong bg-surface shadow-2xl"
      >
        <header className="flex shrink-0 items-start justify-between gap-2 border-b border-line px-4 py-3">
          <div className="min-w-0">
            <h2 className="text-[15px] font-medium text-ink">Generate code</h2>
            <p className="mt-0.5 font-mono text-[11.5px] leading-4 text-muted">
              {stack || 'typescript'} · framework-neutral files · nothing is written until you confirm
            </p>
            <p className="mt-1 text-[11.5px] leading-4 text-muted">
              Emits schema and function files only; no app scaffold, package manifest or dependency install.
            </p>
          </div>
          <IconButton label="Close generate code" size="sm" onClick={requestClose} disabled={busy}>
            <X className="h-3.5 w-3.5" aria-hidden="true" />
          </IconButton>
        </header>

        <div className="min-h-0 flex-1 overflow-y-auto px-4 py-3">
          <div data-generate-summary className="flex flex-wrap items-center gap-1.5">
            <Badge tone="ok">{summary.created} created</Badge>
            <Badge tone="info">{summary.updated} updated</Badge>
            <Badge tone="neutral">{summary.unchanged} unchanged</Badge>
            <Badge tone={summary.blocked > 0 ? 'err' : 'neutral'}>
              {summary.blocked} blocked
            </Badge>
            {summary.links > 0 ? (
              <span className="ml-auto font-mono text-[10.5px] text-faint">
                {summary.links} linked draft{summary.links === 1 ? '' : 's'}
              </span>
            ) : null}
          </div>

          {isBlocked(plan) ? (
            <div
              role="alert"
              className="mt-2 flex items-start gap-2 rounded-md border border-warn/35 bg-warn/10 px-2.5 py-2 text-[12px] leading-5 text-ink"
            >
              <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-warn" aria-hidden="true" />
              <span>
                {plan.blocked} blocked file{plan.blocked === 1 ? '' : 's'} already{' '}
                {plan.blocked === 1 ? 'exists' : 'exist'} without the fnscope marker and will not
                be written. Enable overwrite or use the CLI{' '}
                <span className="font-mono">--overwrite</span> to replace them.
              </span>
            </div>
          ) : null}

          {isBlocked(plan) ? (
            <label className="mt-2 flex items-center gap-2 text-[12px] text-muted">
              <input
                type="checkbox"
                checked={overwrite}
                onChange={(event) => onOverwriteChange(event.target.checked)}
              />
              Replace the blocked files (overwrite)
            </label>
          ) : null}

          <div className="mt-3 space-y-2">
            {plan.files.length ? (
              plan.files.map((file) => (
                <div
                  key={`${file.action}:${file.path}`}
                  data-generate-file
                  className="rounded-md border border-line bg-bg px-2.5 py-2"
                >
                  <div className="flex flex-wrap items-center gap-1.5">
                    <Badge tone={ACTION_TONE[file.action]}>{file.action}</Badge>
                    <span className="min-w-0 flex-1 truncate font-mono text-[11.5px] text-ink">
                      {file.path}
                    </span>
                    <span className="shrink-0 font-mono text-[10.5px] tabular-nums text-faint">
                      {file.bytes} B
                    </span>
                  </div>
                  {file.diff.trim() ? (
                    <pre className="mt-1.5 max-h-40 overflow-auto border border-line bg-panel p-2 font-mono text-[10.5px] leading-4 text-muted">
                      {file.diff}
                    </pre>
                  ) : null}
                </div>
              ))
            ) : (
              <p className="font-mono text-[11.5px] text-faint">
                No files in the plan. Add a schema or draft first.
              </p>
            )}
          </div>

          {error ? (
            <div
              role="alert"
              className="mt-3 flex items-start gap-2 rounded-md border border-err/35 bg-err/10 px-2.5 py-2 text-[12px] leading-5 text-ink"
            >
              <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-err" aria-hidden="true" />
              <span className="whitespace-pre-wrap">{error}</span>
            </div>
          ) : null}
        </div>

        <footer className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-t border-line px-4 py-3">
          <span className="text-[10.5px] text-faint">
            No packages are installed; generation only writes source files.
          </span>
          <div className="flex items-center gap-2">
            <Button type="button" variant="secondary" onClick={requestClose} disabled={busy}>
              Cancel
            </Button>
            <Button
              type="button"
              variant="primary"
              onClick={() => void confirm()}
              disabled={busy || plan.applied || writable === 0}
            >
              {busy ? <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" /> : null}
              {busy
                ? 'Generating…'
                : plan.applied
                  ? 'Applied'
                  : `Generate ${writable} file${writable === 1 ? '' : 's'}`}
            </Button>
          </div>
        </footer>
      </section>
    </div>
  );
}
