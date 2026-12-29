import React from 'react';
import { Check, ChevronDown, ChevronUp, ShieldCheck, XCircle } from 'lucide-react';
import Button from '../components/Button';
import {
  changeStatusLabel,
  clipHunk,
  isCompactPreview,
  patchPreviewLine,
  type ChangeBlueprint,
} from './changeBlueprints';

interface ChangeBlueprintCardProps {
  blueprint: ChangeBlueprint;
  open: boolean;
  busy: boolean;
  onToggle: () => void;
  onAct: (blueprint: ChangeBlueprint, action: 'apply' | 'promote' | 'reject') => void;
}

/** One Change Blueprint preview row with its patches and guarded action buttons. */
export default function ChangeBlueprintCard({
  blueprint,
  open,
  busy,
  onToggle,
  onAct,
}: ChangeBlueprintCardProps) {
  const compact = isCompactPreview(blueprint);
  return (
    <article className="overflow-hidden rounded-xl border border-line bg-bg">
      <button
        type="button"
        aria-expanded={open}
        onClick={onToggle}
        className="flex w-full items-start justify-between gap-3 px-4 py-2.5 text-left transition-colors hover:bg-raised/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-accent/50"
      >
        <span className="min-w-0">
          <span className="flex flex-wrap items-center gap-2">
            <span className="font-medium text-ink">{blueprint.title}</span>
            <span
              className={`rounded border px-1.5 py-0.5 text-[10px] uppercase tracking-[0.04em] ${
                blueprint.status === 'preview'
                  ? 'border-accent/30 bg-accent/10 text-accent'
                  : blueprint.status === 'applied'
                    ? 'border-ok/35 bg-ok/10 text-ok'
                    : blueprint.status === 'promoted'
                      ? 'border-accent/40 bg-accent/15 text-accent'
                      : blueprint.status === 'stale'
                        ? 'border-warn/35 bg-warn/10 text-warn'
                        : 'border-line bg-surface text-muted'
              }`}
            >
              {changeStatusLabel(blueprint.status)}
            </span>
            <span className="font-mono text-[10px] text-faint">
              {blueprint.patches.length} patch{blueprint.patches.length === 1 ? '' : 'es'}
              {compact ? ' · compact' : ''}
            </span>
          </span>
          <span className="mt-0.5 block text-[12px] text-muted">
            {blueprint.summary || blueprint.patches.map(patchPreviewLine).join(' · ')}
          </span>
        </span>
        <span className="mt-0.5 shrink-0 text-faint">
          {open ? (
            <ChevronUp className="h-4 w-4" aria-hidden="true" />
          ) : (
            <ChevronDown className="h-4 w-4" aria-hidden="true" />
          )}
        </span>
      </button>
      {open ? (
        <div className="border-t border-line/70 px-4 py-3">
          {blueprint.annotationIds.length ? (
            <p className="font-mono text-[10.5px] text-faint">
              linked annotations: {blueprint.annotationIds.join(', ')}
            </p>
          ) : null}
          <div className="mt-2 space-y-2">
            {blueprint.patches.map((patch) => (
              <div key={patch.id} className="rounded-lg border border-line/70 bg-surface p-2.5">
                <p className="font-mono text-[11px] text-muted">{patchPreviewLine(patch)}</p>
                <p className="mt-1.5 text-[11.5px] leading-5 text-ink">
                  <span className="text-faint">replace</span>{' '}
                  <code className="rounded bg-err/10 px-1 py-0.5 text-[11px] text-err">
                    {clipHunk(patch.oldText, 120)}
                  </code>
                </p>
                <p className="mt-1 text-[11.5px] leading-5 text-ink">
                  <span className="text-faint">with</span>{' '}
                  <code className="rounded bg-ok/10 px-1 py-0.5 text-[11px] text-ok">
                    {clipHunk(patch.replacement, 120) || '(delete)'}
                  </code>
                </p>
              </div>
            ))}
          </div>
          <div className="mt-3 flex flex-wrap items-center gap-2">
            {blueprint.status === 'preview' ? (
              <>
                <Button size="sm" disabled={busy} onClick={() => onAct(blueprint, 'apply')}>
                  <ShieldCheck className="h-3.5 w-3.5" aria-hidden="true" />
                  Apply targeted hunks
                </Button>
                <Button size="sm" disabled={busy} onClick={() => onAct(blueprint, 'reject')}>
                  <XCircle className="h-3.5 w-3.5" aria-hidden="true" />
                  Reject
                </Button>
              </>
            ) : null}
            {blueprint.status === 'applied' ? (
              <Button size="sm" disabled={busy} onClick={() => onAct(blueprint, 'promote')}>
                <Check className="h-3.5 w-3.5" aria-hidden="true" />
                Promote
              </Button>
            ) : null}
            {blueprint.appliedAt ? (
              <span className="font-mono text-[10.5px] text-faint">
                applied {blueprint.appliedAt}
              </span>
            ) : null}
            {blueprint.promotedAt ? (
              <span className="font-mono text-[10.5px] text-faint">
                promoted {blueprint.promotedAt}
              </span>
            ) : null}
          </div>
        </div>
      ) : null}
    </article>
  );
}
