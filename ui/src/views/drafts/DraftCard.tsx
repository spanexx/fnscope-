import React from 'react';
import { AnnotateTargetButton } from '../../annotations/AnnotationsContext';
import { isCompactDraftSize, type DraftBlockPosition } from '../../drafts/index';
import type { BlueprintSeverity } from '../../blueprints/blueprintCheck';
import type { DraftFnRecord } from '../../types/index';

interface DraftCardProps {
  draft: DraftFnRecord;
  position: DraftBlockPosition;
  selected: boolean;
  resizing: boolean;
  /** Worst blueprint finding severity for this draft; absent means clean. */
  severity?: BlueprintSeverity;
  /** True when the last apply linked this draft to a generated file. */
  generated?: boolean;
  /** Outside the current 1-hop focus set. */
  dimmed?: boolean;
  onHoverEnter: (draftId: string, element: HTMLElement) => void;
  onHoverLeave: () => void;
  onOpen: (draftId: string) => void;
  onSelect: (draftId: string, additive: boolean) => void;
  onPointerDown: (draftId: string, event: React.PointerEvent) => void;
  onStartWire: (draftId: string, event: React.PointerEvent) => void;
  onStartResize: (draftId: string, event: React.PointerEvent<HTMLElement>) => void;
}

/** `1 input` / `2 inputs` keeps the compact counts reading naturally. */
function plural(count: number, word: string): string {
  return `${count} ${word}${count === 1 ? '' : 's'}`;
}

/** Corner dot tone per severity: the canvas never invents a fourth colour. */
const SEVERITY_BADGE: Record<BlueprintSeverity, string> = {
  error: 'bg-err',
  warning: 'bg-warn',
  info: 'bg-accent',
};

/** One draft block: badge, kind, name, module chip, counts, port and resize handle. */
export default function DraftCard({
  draft,
  position,
  selected,
  resizing,
  severity,
  generated = false,
  dimmed = false,
  onHoverEnter,
  onHoverLeave,
  onOpen,
  onSelect,
  onPointerDown,
  onStartWire,
  onStartResize,
}: DraftCardProps) {
  const compact = isCompactDraftSize(position.width, position.height);
  const narrow = position.width < 205;
  // Fill the card with as many input/step preview lines as its height allows;
  // compact keeps only the badge, name and counts.
  const rowBudget = compact ? 0 : Math.max(0, Math.floor((position.height - 96) / 13));
  const previewRows: Array<{ key: string; text: string; muted: string }> = [];
  for (const input of draft.inputs) {
    if (previewRows.length >= rowBudget) break;
    previewRows.push({
      key: `in:${input.id || input.name}`,
      text: input.name,
      muted: `${input.fieldType}${input.required ? ' · req' : ''}`,
    });
  }
  for (const [index, step] of draft.steps.entries()) {
    if (previewRows.length >= rowBudget) break;
    previewRows.push({
      key: `st:${step.id || index}`,
      text: `${index + 1}. ${step.title}`,
      muted: '',
    });
  }

  return (
    <div
      data-draft-card
      data-draft-id={draft.id}
      role="button"
      tabIndex={0}
      aria-label={`Draft function ${draft.name}`}
      className={`group absolute overflow-hidden border bg-panel px-3 py-2.5 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
        resizing
          ? 'z-20 cursor-nwse-resize select-none border-accent shadow-[0_0_0_1px_rgb(var(--accent))]'
          : 'cursor-grab transition-colors'
      } ${selected ? 'border-accent' : 'border-accent/40 hover:border-accent/70'} ${
        dimmed ? 'opacity-25' : ''
      }`}
      style={{ left: position.x, top: position.y, width: position.width, height: position.height }}
      onMouseEnter={(event) => onHoverEnter(draft.id, event.currentTarget)}
      onMouseLeave={onHoverLeave}
      onDoubleClick={(event) => {
        event.stopPropagation();
        if ((event.target as HTMLElement).closest('[data-draft-resize]')) return;
        if ((event.target as HTMLElement).closest('[data-annotate-target]')) return;
        onOpen(draft.id);
      }}
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        if ((event.target as HTMLElement).closest('[data-draft-port]')) return;
        if ((event.target as HTMLElement).closest('[data-draft-resize]')) return;
        if ((event.target as HTMLElement).closest('[data-annotate-target]')) return;
        event.stopPropagation();
        onPointerDown(draft.id, event);
      }}
      onKeyDown={(event) => {
        if ((event.target as HTMLElement).closest('[data-annotate-target]')) return;
        if (event.key === 'Enter') {
          event.preventDefault();
          onOpen(draft.id);
        } else if (event.key === ' ') {
          event.preventDefault();
          onSelect(draft.id, event.shiftKey);
        }
      }}
    >
      {severity ? (
        <span
          data-blueprint-badge
          role="status"
          aria-label={`${severity} blueprint finding`}
          title={`Blueprint finding: ${severity}`}
          className={`pointer-events-none absolute left-1 top-1 h-2 w-2 rounded-full ${SEVERITY_BADGE[severity]}`}
        />
      ) : null}
      <AnnotateTargetButton
        targetKind="draft"
        targetId={draft.id}
        targetName={draft.name}
        className="absolute right-1 top-1 z-20 h-5 px-1"
      />
      <div className="flex min-w-0 items-center gap-1.5 pr-7">
        <span className="shrink-0 border border-accent/40 bg-accent/10 px-1.5 py-0.5 font-mono text-[8.5px] uppercase tracking-[0.12em] text-accent">
          DRAFT FN
        </span>
        <span className="min-w-0 truncate font-mono text-[8.5px] uppercase tracking-[0.1em] text-faint">
          {draft.kind}
        </span>
      </div>
      <div
        className={`mt-1 truncate font-mono font-semibold text-ink ${
          narrow ? 'text-[11.5px]' : 'text-[12.5px]'
        }`}
        title={draft.name}
      >
        {draft.name}
      </div>
      {!compact && draft.module ? (
        <div className="mt-1 flex min-w-0 items-center gap-1">
          <span className="min-w-0 truncate border border-line px-1 py-0.5 font-mono text-[9px] text-muted">
            {draft.module}
          </span>
          {generated ? (
            <span
              data-generated
              className="shrink-0 border border-ok/40 bg-ok/10 px-1 py-0.5 font-mono text-[8.5px] uppercase tracking-[0.12em] text-ok"
            >
              GENERATED
            </span>
          ) : null}
        </div>
      ) : generated ? (
        <div className="mt-1">
          <span
            data-generated
            className="inline-flex border border-ok/40 bg-ok/10 px-1 py-0.5 font-mono text-[8.5px] uppercase tracking-[0.12em] text-ok"
          >
            GENERATED
          </span>
        </div>
      ) : null}
      <div
        className="mt-1 flex items-center gap-1 overflow-hidden whitespace-nowrap font-mono text-[9.5px] text-faint"
        title={`${plural(draft.inputs.length, 'input')} · ${plural(draft.steps.length, 'step')}`}
      >
        <span className="truncate text-ink/70">
          {narrow ? `${draft.inputs.length}in` : plural(draft.inputs.length, 'input')}
        </span>
        <span className="shrink-0">·</span>
        <span className="truncate">
          {narrow ? `${draft.steps.length}st` : plural(draft.steps.length, 'step')}
        </span>
      </div>
      {previewRows.length ? (
        <div className="mt-1 overflow-hidden">
          {previewRows.map((row) => (
            <div
              key={row.key}
              className="flex min-w-0 items-baseline gap-1 font-mono text-[10px] leading-[13px] text-muted"
            >
              <span className="min-w-0 flex-1 truncate text-ink">{row.text}</span>
              {row.muted ? <span className="shrink-0 text-faint">{row.muted}</span> : null}
            </div>
          ))}
        </div>
      ) : null}
      <div
        data-draft-port
        role="button"
        tabIndex={-1}
        aria-label={`Drag from ${draft.name} to a schema to add an edge`}
        title="Drag to a Schema Block to wire an edge"
        className="absolute -right-1.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 rounded-full border-2 border-bg bg-accent opacity-50 transition-opacity group-hover:opacity-100 group-focus-within:opacity-100"
        onPointerDown={(event) => onStartWire(draft.id, event)}
      />
      <div
        data-draft-resize
        role="button"
        tabIndex={-1}
        aria-label={`Resize ${draft.name}`}
        title="Drag to resize; minimize to hide the module chip"
        className={`absolute bottom-0 right-0 h-5 w-5 cursor-nwse-resize touch-none focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
          resizing ? 'text-accent' : 'text-muted/70 hover:text-ink'
        }`}
        onPointerDown={(event) => onStartResize(draft.id, event)}
      >
        <span className="pointer-events-none absolute bottom-[3px] right-[3px] h-2.5 w-2.5 border-b-2 border-r-2 border-current" />
      </div>
    </div>
  );
}
