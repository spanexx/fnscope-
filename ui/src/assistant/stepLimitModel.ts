/**
 * Pure projection for step-limit watcher events. Kept DOM-free so the notice
 * state machine is testable without React.
 */
export type StepLimitNoticeKind = 'review' | 'continued' | 'paused' | 'stopped';

export interface StepLimitView {
  kind: StepLimitNoticeKind;
  label: string;
  decision: string;
  reason: string;
  step: number;
  limit: number;
  softChunk: number;
  automatic: boolean;
  autoContinues: number;
  autoCap: number;
  hardLimit: number;
  scopeId: string;
}

function text(value: unknown): string {
  return typeof value === 'string' ? value.trim() : '';
}

function count(value: unknown): number {
  const parsed = typeof value === 'number' ? value : Number(value);
  return Number.isFinite(parsed) && parsed >= 0 ? Math.trunc(parsed) : 0;
}

/** Converts one StepLimit* event into the UI notice model, or null if unknown. */
export function stepLimitNotice(
  kind: string,
  payload: Record<string, unknown>
): StepLimitView | null {
  if (
    kind !== 'StepLimitReached' &&
    kind !== 'StepLimitContinued' &&
    kind !== 'StepLimitPaused'
  ) {
    return null;
  }
  const decision = text(payload.decision);
  const reason = text(payload.reason);
  const automatic = payload.automatic === true || decision === 'auto';
  let noticeKind: StepLimitNoticeKind;
  if (kind === 'StepLimitContinued') {
    noticeKind = 'continued';
  } else if (kind === 'StepLimitPaused') {
    noticeKind = decision === 'stop' ? 'stopped' : 'paused';
  } else {
    noticeKind = decision === 'stop' ? 'stopped' : 'review';
  }
  const label =
    noticeKind === 'review'
      ? 'Checking progress at the step limit'
      : noticeKind === 'continued'
        ? automatic
          ? 'Continuing automatically'
          : 'Continuing'
        : noticeKind === 'paused'
          ? 'Step limit reached'
          : 'Step limit stopped';
  return {
    kind: noticeKind,
    label,
    decision,
    reason,
    step: count(payload.step),
    limit: count(payload.limit),
    softChunk: count(payload.softChunk),
    automatic,
    autoContinues: count(payload.autoContinues),
    autoCap: count(payload.autoCap),
    hardLimit: count(payload.hardLimit),
    scopeId: text(payload.scopeId),
  };
}

/** One-line notice text for review/continued states. */
export function stepLimitHeadline(view: StepLimitView): string {
  if (view.kind === 'review') return 'Checking progress at the step limit…';
  if (view.kind === 'continued') {
    const prefix = view.automatic ? 'Continuing automatically' : 'Continuing';
    return view.reason ? `${prefix} — ${view.reason}` : `${prefix}…`;
  }
  if (view.kind === 'stopped') return view.reason || 'The hard step cap was reached.';
  return view.reason || 'The progress check paused before continuing.';
}
