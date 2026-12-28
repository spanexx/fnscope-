import React, { useId } from 'react';
import { createPortal } from 'react-dom';
import type { DraftEdgeCheck } from '../../drafts/index';
import type { EdgeTargetKind } from '../../types/index';

export interface DraftEdgeDialogState {
  draftId: string;
  targetSchemaId: string;
  targetKind?: EdgeTargetKind;
  edgeId?: string;
  x: number;
  y: number;
  kind: string;
  label: string;
}

interface DraftEdgeDialogProps {
  dialog: DraftEdgeDialogState;
  targetName: string;
  check: DraftEdgeCheck | null;
  editing: boolean;
  onChange: (patch: Partial<DraftEdgeDialogState>) => void;
  onSave: () => void;
  onCancel: () => void;
  onDelete: () => void;
}

const EDGE_KINDS = ['reads', 'mutates', 'creates', 'deletes'];

/** Edge drop editor: kind presets, custom label, live duplicate hint and delete. */
export default function DraftEdgeDialog({
  dialog,
  targetName,
  check,
  editing,
  onChange,
  onSave,
  onCancel,
  onDelete,
}: DraftEdgeDialogProps) {
  const kindListId = useId();

  return createPortal(
    <div
      role="dialog"
      aria-label={editing ? 'Edit draft edge' : 'New draft edge'}
      className="fixed z-40 w-[264px] border border-line-strong bg-panel p-2.5 shadow-2xl"
      style={{
        left: Math.min(window.innerWidth - 276, Math.max(8, dialog.x + 12)),
        top: Math.min(window.innerHeight - 230, Math.max(8, dialog.y - 36)),
      }}
      onClick={(event) => event.stopPropagation()}
    >
      <div className="mb-2 font-mono text-[9px] uppercase tracking-[0.14em] text-faint">
        {editing ? 'Edit draft edge' : 'New draft edge'}
      </div>
      <div className="mb-2 truncate font-mono text-[10.5px] text-ink">→ {targetName}</div>
      <label className="mb-1 block">
        <span className="mb-0.5 block font-mono text-[9px] uppercase tracking-[0.12em] text-faint">
          Kind
        </span>
        <input
          className="h-7 w-full rounded border border-line bg-bg px-1.5 font-mono text-[11px]"
          list={kindListId}
          value={dialog.kind}
          onChange={(event) => onChange({ kind: event.target.value })}
          autoFocus
        />
      </label>
      <label className="mb-2 block">
        <span className="mb-0.5 block font-mono text-[9px] uppercase tracking-[0.12em] text-faint">
          Custom label
        </span>
        <input
          className="h-7 w-full rounded border border-line bg-bg px-1.5 font-mono text-[11px]"
          value={dialog.label}
          placeholder="optional"
          onChange={(event) => onChange({ label: event.target.value })}
        />
      </label>
      <datalist id={kindListId}>
        {EDGE_KINDS.map((option) => (
          <option key={option} value={option} />
        ))}
      </datalist>
      {check ? (
        <div
          className={`mb-2 border px-1.5 py-1 font-mono text-[9.5px] ${
            check.verdict === 'invalid'
              ? 'border-err/50 bg-err/10 text-err'
              : check.verdict === 'warning'
                ? 'border-warn/50 bg-warn/10 text-warn'
                : 'border-line text-faint'
          }`}
        >
          {check.reason || (editing ? 'Editing this edge' : 'Wires the draft to this schema')}
        </div>
      ) : null}
      <div className="flex items-center gap-1">
        {editing ? (
          <button
            type="button"
            className="h-7 border border-err/40 bg-err/10 px-2 font-mono text-[10px] text-err"
            onClick={onDelete}
          >
            Delete
          </button>
        ) : null}
        <span className="flex-1" />
        <button
          type="button"
          className="h-7 border border-line px-2 font-mono text-[10px] text-muted"
          onClick={onCancel}
        >
          Cancel
        </button>
        <button
          type="button"
          disabled={check?.verdict === 'invalid'}
          className="h-7 border border-accent bg-accent px-2 font-mono text-[10px] text-accent-ink disabled:cursor-not-allowed disabled:opacity-40"
          onClick={onSave}
        >
          Save
        </button>
      </div>
    </div>,
    document.body
  );
}
