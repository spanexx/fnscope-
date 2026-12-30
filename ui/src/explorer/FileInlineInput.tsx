import React, { useEffect, useRef, useState } from 'react';
import {
  joinExplorerPath,
  validateNewDirectoryPath,
  validateNewFilePath,
  validateRenameTarget,
} from '../files/fileManagement';

export type InlineMode = 'file' | 'folder' | 'rename';

interface FileInlineInputProps {
  mode: InlineMode;
  /** Directory the new entry is created in (empty = scope root). */
  folder: string;
  /** Existing full path for rename mode. */
  initial?: string;
  renameFrom?: string;
  existingPaths: string[];
  existingDirectories: string[];
  onCancel: () => void;
  onSubmit: (path: string) => Promise<boolean>;
  /** Nested in the target folder row instead of the top explorer banner. */
  embedded?: boolean;
}

/** IDE-style inline name input rendered inside the sidebar instead of a modal. */
export default function FileInlineInput({
  mode,
  folder,
  initial = '',
  renameFrom = '',
  existingPaths,
  existingDirectories,
  onCancel,
  onSubmit,
  embedded = false,
}: FileInlineInputProps) {
  const [value, setValue] = useState(initial);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    inputRef.current?.focus();
    inputRef.current?.select();
  }, []);

  const submit = async () => {
    if (busy) return;
    const joined = mode === 'rename' ? value.trim() : joinExplorerPath(folder, value);
    const checked =
      mode === 'rename'
        ? validateRenameTarget(joined, renameFrom, existingPaths)
        : mode === 'folder'
          ? validateNewDirectoryPath(joined, existingPaths, existingDirectories)
          : validateNewFilePath(joined, existingPaths);
    if (!checked.ok) {
      setError(checked.message);
      inputRef.current?.focus();
      return;
    }
    setBusy(true);
    setError(null);
    const accepted = await onSubmit(checked.path);
    setBusy(false);
    if (!accepted) {
      setError(`Could not save ${checked.path}.`);
      inputRef.current?.focus();
    }
  };

  const commitOnBlur = () => {
    if (busy) return;
    const trimmed = value.trim();
    if (!trimmed || (mode === 'rename' && trimmed === initial.trim())) {
      onCancel();
      return;
    }
    void submit();
  };

  const title = mode === 'rename' ? 'Rename' : mode === 'folder' ? 'New folder' : 'New file';
  return (
    <div
      data-explorer-inline-input={mode}
      className={
        embedded
          ? 'rounded-md border border-accent/35 bg-panel/80 p-1'
          : 'border-b border-accent/30 bg-panel/90 px-2 py-1.5'
      }
    >
      <input
        ref={inputRef}
        aria-label={title}
        data-file-inline-field
        value={value}
        onChange={(event) => {
          setValue(event.target.value);
          if (error) setError(null);
        }}
        onBlur={commitOnBlur}
        onKeyDown={(event) => {
          if (event.key === 'Escape') {
            event.preventDefault();
            event.stopPropagation();
            onCancel();
          } else if (event.key === 'Enter') {
            event.preventDefault();
            void submit();
          }
        }}
        placeholder={mode === 'folder' ? 'folder-name' : 'file-name'}
        disabled={busy}
        autoComplete="off"
        spellCheck={false}
        className="h-8 w-full rounded border border-accent/50 bg-surface px-2 font-mono text-[12.5px] text-ink placeholder:text-faint focus:border-accent focus:outline-none focus:ring-1 focus:ring-accent/30 disabled:opacity-50"
      />
      {error ? (
        <p role="alert" data-file-inline-error className="mt-1.5 text-[11.5px] text-err">
          {error}
        </p>
      ) : null}
    </div>
  );
}
