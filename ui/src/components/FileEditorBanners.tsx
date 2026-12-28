import React from 'react';
import { AlertTriangle } from 'lucide-react';
import Button from './Button';
import type { FileConflict } from './fileEditorModel';

/** Conflict and save-error banners for the open file editor. */
export default function FileEditorBanners({
  conflict,
  error,
  saving,
  onReload,
  onOverwrite,
}: {
  conflict: FileConflict | null;
  error: string | null;
  saving: boolean;
  onReload: () => void;
  onOverwrite: () => void;
}) {
  return (
    <>
      {conflict ? (
        <div
          role="alert"
          data-file-conflict
          className="flex shrink-0 flex-wrap items-center gap-2 border-b border-warn/40 bg-warn/10 px-3 py-2 text-[12px] leading-5 text-ink"
        >
          <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-warn" aria-hidden="true" />
          <span className="min-w-0 flex-1">
            <strong className="font-semibold">File changed on disk.</strong> Reload to discard
            local edits, or overwrite with the editor buffer.
          </span>
          <Button size="sm" variant="secondary" onClick={onReload}>
            Reload
          </Button>
          <Button size="sm" variant="primary" onClick={onOverwrite} disabled={saving}>
            Overwrite
          </Button>
        </div>
      ) : null}

      {error ? (
        <div
          role="alert"
          className="shrink-0 border-b border-err/35 bg-err/10 px-3 py-2 text-[12px] leading-5 text-err"
        >
          {error}
        </div>
      ) : null}
    </>
  );
}
