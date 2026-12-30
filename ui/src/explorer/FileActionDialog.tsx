import React, { useEffect, useState } from 'react';
import { FilePlus2, PenLine } from 'lucide-react';
import AppModal from '../components/AppModal';
import Button from '../components/Button';
import { INPUT, LABEL, TEXTAREA } from '../components/formStyles';
import { validateNewFilePath, validateRenameTarget } from '../files/fileManagement';

/** What the explorer's file action dialog is currently editing. */
export type FileDialogRequest =
  | { mode: 'create'; initialPath: string }
  | { mode: 'rename'; path: string };

interface FileActionDialogProps {
  request: FileDialogRequest | null;
  existingPaths: string[];
  onClose: () => void;
  /** Resolves true when the server accepted the create/rename. */
  onSubmit: (path: string, content: string) => Promise<boolean>;
}

/** In-app create/rename form; never relies on browser prompt dialogs. */
export default function FileActionDialog({
  request,
  existingPaths,
  onClose,
  onSubmit,
}: FileActionDialogProps) {
  const [path, setPath] = useState('');
  const [content, setContent] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const creating = request?.mode === 'create';

  useEffect(() => {
    if (!request) return;
    setPath(request.mode === 'create' ? request.initialPath : request.path);
    setContent('');
    setError(null);
    setBusy(false);
  }, [request]);

  const submit = async (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!request || busy) return;
    const checked = creating
      ? validateNewFilePath(path, existingPaths)
      : validateRenameTarget(path, request.path, existingPaths);
    if (!checked.ok) {
      setError(checked.message);
      return;
    }
    setBusy(true);
    setError(null);
    const accepted = await onSubmit(checked.path, creating ? content : '');
    setBusy(false);
    if (accepted) onClose();
  };

  const title = creating ? 'New file' : 'Rename file';
  return (
    <AppModal
      open={Boolean(request)}
      onClose={busy ? () => undefined : onClose}
      title={title}
      eyebrow="Explorer"
      icon={
        creating ? (
          <FilePlus2 className="h-4 w-4" aria-hidden="true" />
        ) : (
          <PenLine className="h-4 w-4" aria-hidden="true" />
        )
      }
      busy={busy}
      maxWidthClass="max-w-[460px]"
      footer={
        <>
          <Button variant="secondary" onClick={onClose} disabled={busy}>
            Cancel
          </Button>
          <Button
            variant="primary"
            type="submit"
            form="file-action-form"
            disabled={busy}
            data-file-dialog-submit
          >
            {busy ? 'Working…' : creating ? 'Create file' : 'Rename'}
          </Button>
        </>
      }
    >
      <form
        id="file-action-form"
        onSubmit={(event) => void submit(event)}
        data-file-dialog={creating ? 'create' : 'rename'}
      >
        <label htmlFor="file-action-path" className={LABEL}>
          {creating ? 'File path' : 'New path'}
        </label>
        <input
          id="file-action-path"
          data-file-path-input
          className={INPUT}
          value={path}
          onChange={(event) => setPath(event.target.value)}
          placeholder="src/new-file.ts"
          disabled={busy}
          autoComplete="off"
          spellCheck={false}
        />
        {creating ? (
          <>
            <label htmlFor="file-action-content" className={`${LABEL} mt-3`}>
              Initial content (optional)
            </label>
            <textarea
              id="file-action-content"
              data-file-content-input
              className={`${TEXTAREA} h-28`}
              value={content}
              onChange={(event) => setContent(event.target.value)}
              placeholder="Start typing, or leave empty and edit after creating."
              disabled={busy}
              spellCheck={false}
            />
          </>
        ) : request ? (
          <p className="mt-2 text-[12px] leading-4 text-muted">
            Moving <span className="font-mono text-ink">{request.path}</span> updates
            the open editor path and refreshes the graph.
          </p>
        ) : null}
        {error ? (
          <p role="alert" data-file-dialog-error className="mt-2 text-[12px] text-err">
            {error}
          </p>
        ) : null}
      </form>
    </AppModal>
  );
}
