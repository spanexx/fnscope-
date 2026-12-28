/**
 * Pure header, session-pill and Blueprint-strip presentation helpers. DOM-free
 * so the collapsed header pill, popover rows and strip copy are unit-testable.
 */
import type {
  AgentSessionView,
  BlueprintInspection,
  DraftFnRecord,
  FnRecord,
  ToolMode,
} from '../types/index';

/** Segmented MODE order shown in the session pill popover. */
export const ASSISTANT_TOOL_MODES: ToolMode[] = ['mcp', 'both', 'cli', 'code'];

/** Header pill copy: `OpenCode · Both · 5` (the dot and caret are rendered separately). */
export function sessionPillSummary(input: {
  engineName: string;
  modeLabel: string;
  sessionCount: number;
}): string {
  const parts: string[] = [];
  const engine = input.engineName.trim() || 'Assistant';
  parts.push(engine);
  const mode = input.modeLabel.trim();
  if (mode) parts.push(mode);
  if (Number.isFinite(input.sessionCount) && input.sessionCount > 0) {
    parts.push(String(Math.floor(input.sessionCount)));
  }
  return parts.join(' \u00b7 ');
}

/** Header title: `applyToFranchise() · Hospitality`, or just the project label. */
export function assistantHeaderLabel(
  fnName: string | null | undefined,
  scopeLabel: string | null | undefined
): { target: string; project: string; full: string } {
  const project = (scopeLabel ?? '').trim() || 'Project';
  const target = fnName?.trim() ? `${fnName.trim()}()` : '';
  return {
    target: target || project,
    project: target ? project : '',
    full: target ? `${target} \u00b7 ${project}` : project,
  };
}

/** Strip copy and tone for `Blueprint · Not run · 16 steps · 0 callers`. */
export function blueprintStripSummary(input: {
  inspection: BlueprintInspection | null;
  inspecting: boolean;
  error: string | null;
  steps: number;
  callers: number;
}): {
  status: string;
  metric: string;
  label: string;
  tone: 'muted' | 'accent' | 'warn' | 'err' | 'ok';
} {
  const steps = Math.max(0, Math.floor(input.steps));
  const callers = Math.max(0, Math.floor(input.callers));
  const metric = `${steps} step${steps === 1 ? '' : 's'} \u00b7 ${callers} caller${callers === 1 ? '' : 's'}`;
  let status = 'Not run';
  let tone: 'muted' | 'accent' | 'warn' | 'err' | 'ok' = 'muted';
  if (input.inspecting) {
    status = 'Inspecting\u2026';
    tone = 'accent';
  } else if (input.inspection) {
    const issues = input.inspection.issues;
    if (!issues.length) {
      status = 'Ready';
      tone = 'ok';
    } else {
      status = `${issues.length} issue${issues.length === 1 ? '' : 's'}`;
      tone = issues.some((issue) => issue.severity === 'error')
        ? 'err'
        : issues.some((issue) => issue.severity === 'warning')
          ? 'warn'
          : 'accent';
    }
  } else if (input.error) {
    status = 'Inspect failed';
    tone = 'err';
  }
  return { status, metric, label: `Blueprint \u00b7 ${status} \u00b7 ${metric}`, tone };
}

/** Steps and callers shown by the strip and the Blueprint State rail card. */
export function blueprintScopeCounts(
  fn: Pick<FnRecord, 'steps' | 'calledBy'> | null,
  drafts: readonly Pick<DraftFnRecord, 'steps'>[]
): { steps: number; callers: number } {
  if (fn) return { steps: fn.steps.length, callers: fn.calledBy.length };
  return {
    steps: drafts.reduce((total, draft) => total + draft.steps.length, 0),
    callers: 0,
  };
}

/** `v1.19.5` style engine version; empty when the descriptor has none. */
export function engineVersionLabel(version: string | null | undefined): string {
  const trimmed = (version ?? '').trim();
  if (!trimmed) return '';
  return trimmed.startsWith('v') ? trimmed : `v${trimmed}`;
}

/** Compact relative time for session rows (`now`, `12m ago`, `2h ago`, `1d ago`). */
export function relativeSessionTime(iso: string | null | undefined, nowMs: number): string {
  const parsed = iso ? Date.parse(iso) : Number.NaN;
  if (!Number.isFinite(parsed) || !Number.isFinite(nowMs)) return '';
  const delta = Math.max(0, nowMs - parsed);
  const seconds = Math.floor(delta / 1000);
  if (seconds < 60) return 'now';
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes}m ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours}h ago`;
  const days = Math.floor(hours / 24);
  return `${days}d ago`;
}

/** Title for one session row; the main orchestrator gets the header label. */
export function sessionRowTitle(
  row: Pick<AgentSessionView, 'sessionKind' | 'label' | 'ownerKey'>,
  headerFull: string
): string {
  const label = row.label.trim();
  if (row.sessionKind === 'main') {
    return label && label.toLowerCase() !== 'main' ? label : headerFull;
  }
  return label || row.ownerKey || row.sessionKind;
}

/** Orders session rows for the popover: main first, then newest updated. */
export function orderSessionRows(
  rows: readonly AgentSessionView[]
): AgentSessionView[] {
  return [...rows].sort((left, right) => {
    const leftMain = left.sessionKind === 'main' ? 0 : 1;
    const rightMain = right.sessionKind === 'main' ? 0 : 1;
    if (leftMain !== rightMain) return leftMain - rightMain;
    return Date.parse(right.updatedAt || '') - Date.parse(left.updatedAt || '');
  });
}
