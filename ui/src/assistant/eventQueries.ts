/** Pure queries over an agent event list, kept separate to bound the projection module. */
import type { AgentEventView, AgentFocus, AgentFocusKind } from '../types/index';

function text(value: unknown): string {
  return typeof value === 'string' ? value : '';
}

function record(value: unknown): Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
}

/** One unresolved approval request from a turn's durable events. */
export interface PendingPermission {
  /** Provider request id used by the reply route. */
  callId: string;
  /** Canonical fnscope action, e.g. `workspace.generateCode`. */
  action: string;
  /** Human-readable preview shown on the approval card. */
  preview: string;
  /** Files/commands named by the request, when any. */
  resources?: string[];
}

/** Returns approvals still waiting for a reply, in event order. */
export function pendingPermissions(
  events: readonly AgentEventView[] | undefined
): PendingPermission[] {
  if (!Array.isArray(events) || !events.length) return [];
  const asked = new Map<string, PendingPermission>();
  const replied = new Set<string>();
  for (const event of events) {
    if (event.kind === 'PermissionAsked' && event.callId) {
      const payload = record(event.payload);
      const resources = Array.isArray(payload.resources)
        ? payload.resources.map((entry) => text(entry)).filter(Boolean)
        : [];
      asked.set(event.callId, {
        callId: event.callId,
        action: text(payload.action) || 'Action',
        preview: text(payload.preview),
        ...(resources.length ? { resources } : {}),
      });
    }
    if (event.kind === 'PermissionReplied' && event.callId) {
      replied.add(event.callId);
    }
  }
  return [...asked.values()].filter((entry) => !replied.has(entry.callId));
}

/** The last resolved focus across one event list; `none` clears it. */
export function scopeFocus(
  events: readonly AgentEventView[] | undefined
): AgentFocus | null {
  if (!Array.isArray(events) || !events.length) return null;
  let focus: AgentFocus | null = null;
  for (const event of events) {
    if (event.kind !== 'FocusChanged') continue;
    const payload = record(event.payload);
    const kind = text(payload.targetKind);
    const id = text(payload.id);
    if (kind === 'none' || !id) {
      focus = null;
      continue;
    }
    if (!['function', 'class', 'file', 'module', 'project', 'draft', 'schema'].includes(kind)) continue;
    focus = {
      kind: kind as AgentFocusKind,
      id,
      name: text(payload.name) || id,
      ...(text(payload.file) ? { file: text(payload.file) } : {}),
    };
  }
  return focus;
}
