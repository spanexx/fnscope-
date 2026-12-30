import React, { useState } from 'react';
import ConfirmDialog from '../components/ConfirmDialog';
import { fileName } from '../files/fileManagement';

interface ExplorerDeleteDialogProps {
  target: string | null;
  onClose: () => void;
  onDeleteFile: (path: string) => Promise<boolean>;
}

/** Confirmation for deleting a file; closes only after the server accepts it. */
export default function ExplorerDeleteDialog({
  target,
  onClose,
  onDeleteFile,
}: ExplorerDeleteDialogProps) {
  const [deleting, setDeleting] = useState(false);
  const remove = async () => {
    if (!target || deleting) return;
    setDeleting(true);
    const removed = await onDeleteFile(target);
    setDeleting(false);
    if (removed) onClose();
  };
  return (
    <ConfirmDialog
      open={Boolean(target)}
      title={target ? `Delete ${fileName(target)}` : 'Delete file'}
      body={
        <>
          Delete <span className="font-mono text-ink">{target}</span>? This cannot be undone. Open
          editors for this file will close.
        </>
      }
      confirmLabel="Delete"
      danger
      busy={deleting}
      onCancel={() => {
        if (!deleting) onClose();
      }}
      onConfirm={() => void remove()}
    />
  );
}
