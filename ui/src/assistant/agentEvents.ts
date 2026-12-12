/**
 * Pure mapping from the append-only agent event stream to Execution Scope step
 * rows. Kept DOM-free so the projection is testable and later SSE frames use the
 * same rendering rules as hydrated events.
 */
import type { AgentEventView } from '../lib/types';

/** Visual state of one event row. */
export type ScopeEventStepState = 'working' | 'done' | 'failed' | 'approval' | 'info';

/** One rendered row inside an Execution Scope. */
export interface ScopeEventStep {
  id: string;
  kind: string;
  label: string;
  detail?: string;
  state: ScopeEventStepState;
  /** Provider call id for a pending permission row. */
  callId?: string;
  /** True when an invocation was simulated, not executed. */
  simulated?: boolean;
  /** Child scope opened by this observation, when it delegated. */
  childScopeId?: string;
  /** Full structured tool result, rendered in an expandable block. */
  output?: string;
}

function text(value: unknown): string {
  return typeof value === 'string' ? value : '';
}

function record(value: unknown): Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
}

/** Converts one event to a row, or null when the event belongs in the header/footer. */
export function scopeEventStep(event: AgentEventView): ScopeEventStep | null {
  const payload = record(event.payload);
  const id = `event-${event.seq}`;
  switch (event.kind) {
    case 'StepStarted': {
      const step = Number(payload.step ?? 0);
      const max = Number(payload.maxSteps ?? 0);
      const label = max > 0 ? `Step ${step}/${max}` : `Step ${step}`;
      return { id, kind: event.kind, label, state: 'working' };
    }
    case 'ThoughtSummary': {
      const summary = text(payload.summary).trim();
      return summary ? { id, kind: event.kind, label: 'Thinking', detail: summary, state: 'info' } : null;
    }
    case 'PlanUpdated':
      // The checklist renders above the rows, not as a row of its own.
      return null;
    case 'ActionStarted': {
      const label = text(payload.label) || 'Running...';
      return { id, kind: event.kind, label, state: 'working' };
    }
    case 'ActionProposed': {
      const tool = text(payload.tool) || 'action';
      const preview = text(payload.argsPreview);
      return {
        id,
        kind: event.kind,
        label: tool,
        ...(preview ? { detail: preview } : {}),
        state: 'working',
      };
    }
    case 'PermissionAsked': {
      const action = text(payload.action) || 'Action';
      const preview = text(payload.preview);
      return {
        id,
        kind: event.kind,
        label: `${action} needs approval`,
        ...(preview ? { detail: preview } : {}),
        state: 'approval',
        ...(event.callId ? { callId: event.callId } : {}),
      };
    }
    case 'PermissionReplied': {
      const reply = text(payload.reply) || 'replied';
      const feedback = text(payload.feedback);
      return {
        id,
        kind: event.kind,
        label: `Approval: ${reply}`,
        ...(feedback ? { detail: feedback } : {}),
        state: reply === 'reject' ? 'failed' : 'info',
      };
    }
    case 'Observation': {
      const summary = text(payload.summary) || 'Observed';
      const ok = payload.ok !== false;
      const simulated = payload.simulated === true;
      const childScopeId = text(payload.childScopeId);
      const output = text(payload.output);
      return {
        id,
        kind: event.kind,
        label: ok ? 'Observed' : 'Observation failed',
        detail: simulated ? `${summary} (simulated)` : summary,
        state: ok ? 'done' : 'failed',
        ...(simulated ? { simulated: true } : {}),
        ...(childScopeId ? { childScopeId } : {}),
        ...(output ? { output } : {}),
      };
    }
    case 'Diagnostics': {
      const command = text(payload.command) || 'diagnostics';
      const errors = Array.isArray(payload.errors)
        ? payload.errors.map((entry) => text(entry)).filter(Boolean)
        : [];
      const ok = payload.ok !== false;
      return {
        id,
        kind: event.kind,
        label: ok ? `Diagnostics passed` : `Diagnostics failed`,
        detail: errors.length ? `${command}: ${errors.join('; ')}` : command,
        state: ok ? 'done' : 'failed',
      };
    }
    case 'ActionFailed': {
      const error = text(payload.error) || 'Action failed';
      return { id, kind: event.kind, label: 'Action failed', detail: error, state: 'failed' };
    }
    default:
      // ScopeOpened, ScopeSealed and unknown events are not step rows.
      return null;
  }
}

/** Maps a whole event list, preserving order and dropping header/footer events. */
export function scopeEventSteps(events: readonly AgentEventView[] | undefined): ScopeEventStep[] {
  if (!events?.length) return [];
  const steps: ScopeEventStep[] = [];
  const byCall = new Map<string, number>();
  for (const event of events) {
    const step = scopeEventStep(event);
    if (!step) continue;
    const callId = event.callId ?? undefined;
    const index = callId ? byCall.get(callId) : undefined;
    if (index !== undefined) {
      const previous = steps[index];
      if (event.kind === 'ActionStarted') {
        steps[index] = { ...previous, label: step.label, state: 'working' };
        continue;
      }
      if (event.kind === 'Observation' || event.kind === 'ActionFailed') {
        steps[index] = {
          ...previous,
          label: step.label,
          state: step.state,
          ...(step.detail ? { detail: step.detail } : {}),
          ...(step.output ? { output: step.output } : {}),
          ...(step.simulated ? { simulated: true } : {}),
          ...(step.childScopeId ? { childScopeId: step.childScopeId } : {}),
        };
        continue;
      }
      if (event.kind === 'PermissionAsked') {
        steps[index] = {
          ...previous,
          kind: 'PermissionAsked',
          label: step.label,
          state: 'approval',
          ...(step.detail ? { detail: step.detail } : {}),
          ...(step.callId ? { callId: step.callId } : {}),
        };
        continue;
      }
      if (event.kind === 'PermissionReplied') {
        steps[index] = {
          ...previous,
          kind: 'PermissionReplied',
          label: step.label,
          state: step.state,
          callId: undefined,
          ...(step.detail ? { detail: step.detail } : {}),
        };
        continue;
      }
    }
    steps.push(step);
    if (callId) byCall.set(callId, steps.length - 1);
  }
  return steps;
}

/** Latest ordered plan rendered above the step rows. */
export function scopePlan(events: readonly AgentEventView[] | undefined): string[] {
  if (!events?.length) return [];
  for (let index = events.length - 1; index >= 0; index -= 1) {
    const event = events[index];
    if (event.kind !== 'PlanUpdated') continue;
    const steps = event.payload.steps;
    if (!Array.isArray(steps)) return [];
    return steps.map((step) => text(step)).filter(Boolean);
  }
  return [];
}
