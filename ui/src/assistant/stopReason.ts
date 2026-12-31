/**
 * Pure derivation of why an Execution Scope stopped. Every sealed scope gets a
 * human stop line so provider, quota, cancellation and error endings are visible.
 */
import type { AgentEventView, AssistantMessageStatus } from '../types/index';

/** Closed stop vocabulary; unknown non-final reasons fold into `error`. */
export type ScopeStopKind =
  | 'final'
  | 'cancelled'
  | 'step_limit'
  | 'error'
  | 'permission_denied'
  | 'interrupted';

/** Everything the drawer and live ticker need to explain one sealed scope. */
export interface ScopeStop {
  kind: ScopeStopKind;
  /** Short label such as `Cancelled`, `Step limit` or `Error`. */
  label: string;
  /** Human error/stop detail with no prefix; empty for a clean final exit. */
  detail: string;
  /** Full footer line, e.g. `Stopped: quota exceeded...`. */
  footer: string;
  /** True when the scope needs attention rather than a clean completion. */
  attention: boolean;
}

const STOP_LABELS: Record<
  Exclude<ScopeStopKind, 'final' | 'error'>,
  string
> = {
  cancelled: 'Cancelled',
  step_limit: 'Step limit',
  permission_denied: 'Permission denied',
  interrupted: 'Interrupted',
};

/** Collapses whitespace so a provider error renders as one footer line. */
function text(value: unknown): string {
  return typeof value === 'string' ? value.replace(/\s+/g, ' ').trim() : '';
}

/** Keeps a long provider error readable without breaking the footer. */
function clip(value: string, max = 120): string {
  return value.length > max ? `${value.slice(0, max - 1)}\u2026` : value;
}

/** Maps a raw seal reason onto the closed stop vocabulary; null when unknown. */
function sealKind(reason: string): ScopeStopKind | null {
  const key = reason.trim().toLowerCase().replace(/[\s-]+/g, '_');
  if (key === 'final' || key === 'complete' || key === 'done' || key === 'exited') {
    return 'final';
  }
  if (key === 'cancelled' || key === 'canceled' || key === 'aborted' || key === 'stopped') {
    return 'cancelled';
  }
  if (
    key === 'step_limit' ||
    key === 'steplimit' ||
    key === 'max_steps' ||
    key === 'iteration_limit'
  ) {
    return 'step_limit';
  }
  if (key === 'permission_denied' || key === 'denied') return 'permission_denied';
  if (key === 'interrupted' || key === 'timeout') return 'interrupted';
  if (key === 'error' || key === 'failed' || key === 'failure') return 'error';
  return null;
}

/** Latest ScopeSealed row, when the scope ever sealed. */
function lastSeal(events: readonly AgentEventView[]): AgentEventView | undefined {
  for (let index = events.length - 1; index >= 0; index -= 1) {
    if (events[index].kind === 'ScopeSealed') return events[index];
  }
  return undefined;
}

/**
 * Latest ActionFailed error that no later Observation corrected. Engine errors
 * (`callId: "engine"`) never belong to a tool proposal and always count.
 */
function uncorrectedFailure(events: readonly AgentEventView[]): string {
  const toolByCall = new Map<string, string>();
  for (const event of events) {
    if (event.kind !== 'ActionProposed' || !event.callId) continue;
    const tool = text(event.payload?.tool);
    if (tool) toolByCall.set(event.callId, tool);
  }
  const lastSuccess = new Map<string, number>();
  events.forEach((event, index) => {
    const tool = event.callId ? toolByCall.get(event.callId) : undefined;
    if (tool && event.kind === 'Observation' && event.payload?.ok !== false) {
      lastSuccess.set(tool, index);
    }
  });
  for (let index = events.length - 1; index >= 0; index -= 1) {
    const event = events[index];
    if (event.kind !== 'ActionFailed') continue;
    const error = text(event.payload?.error);
    if (!error) continue;
    if ((event.callId ?? '').toLowerCase() === 'engine') return error;
    const tool = event.callId ? toolByCall.get(event.callId) : undefined;
    if (!tool) return error;
    const success = lastSuccess.get(tool);
    if (success === undefined || success < index) return error;
  }
  return '';
}

/** First failed diagnostics message, used when no explicit stop error exists. */
function failedDiagnostics(events: readonly AgentEventView[]): string {
  for (let index = events.length - 1; index >= 0; index -= 1) {
    const event = events[index];
    if (event.kind !== 'Diagnostics' || event.payload?.ok !== false) continue;
    const errors = Array.isArray(event.payload.errors)
      ? event.payload.errors.map((entry) => text(entry)).filter(Boolean)
      : [];
    return errors[0] ?? 'Diagnostics failed';
  }
  return '';
}

/** Builds a stop record from a kind and optional detail. */
function buildStop(kind: ScopeStopKind, rawDetail: string): ScopeStop {
  if (kind === 'final') {
    return {
      kind,
      label: 'Exited',
      detail: '',
      footer: 'Scope sealed \u00b7 Exited',
      attention: false,
    };
  }
  const detail = clip(rawDetail);
  if (kind === 'error') {
    const label = 'Error';
    const footer = detail && detail.toLowerCase() !== 'error'
      ? `Stopped: ${detail}`
      : 'Stopped: Error';
    return { kind, label, detail: detail || 'Error', footer, attention: true };
  }
  const label = STOP_LABELS[kind];
  return {
    kind,
    label,
    detail,
    footer: detail ? `Stopped: ${label} \u00b7 ${detail}` : `Stopped: ${label}`,
    attention: true,
  };
}

/** Derives one sealed scope's stop reason from events, terminal flag and status. */
export function deriveScopeStop(
  events: readonly AgentEventView[],
  options: { terminal?: boolean; status?: AssistantMessageStatus } = {}
): ScopeStop {
  const seal = lastSeal(events);
  const payload = seal?.payload ?? {};
  const reason = text(payload.reason);
  const sealMessage =
    text(payload.message) || text(payload.error) || text(payload.detail);
  const actionError = uncorrectedFailure(events);
  if (seal || reason) {
    const kind = reason ? sealKind(reason) : null;
    if (kind === 'cancelled' || kind === 'step_limit' || kind === 'permission_denied' || kind === 'interrupted') {
      return buildStop(kind, sealMessage);
    }
    if (kind === 'error') {
      return buildStop('error', sealMessage || actionError || reason);
    }
    if (kind === 'final') {
      return actionError ? buildStop('error', actionError) : buildStop('final', '');
    }
    if (reason) {
      return buildStop('error', sealMessage || reason);
    }
  }
  if (actionError) return buildStop('error', actionError);
  const diagnostics = failedDiagnostics(events);
  if (diagnostics) return buildStop('error', diagnostics);
  if (options.terminal) {
    if (options.status === 'complete') return buildStop('final', '');
    if (options.status === 'error' || options.status === 'failed') {
      return buildStop('error', '');
    }
    return buildStop('interrupted', '');
  }
  return buildStop('final', '');
}
