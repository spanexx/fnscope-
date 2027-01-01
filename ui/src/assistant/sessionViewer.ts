/**
 * Pure session-tree rules for the drawer viewer. The panel owns fetching; this
 * module only decides what the breadcrumb, sibling pills and read-only banner
 * show, so the same rules can be tested without a DOM.
 */
import type { AgentSessionView } from '../types/index';

/** Breadcrumb separator between the orchestrator and the open session. */
const CRUMB_SEPARATOR = ' \u203a ';

/** Human label for one session kind; unknown kinds stay renderable as `Session`. */
export function sessionKindLabel(kind: string): string {
  if (kind === 'main') return 'Orchestrator';
  if (kind === 'subagent') return 'Sub-agent';
  if (kind === 'watcher') return 'Watcher';
  return 'Session';
}

/** Readable lifecycle label; unknown statuses pass through untouched. */
export function sessionStatusLabel(status: string): string {
  const key = status.trim().toLowerCase();
  if (!key) return 'Unknown';
  if (key === 'running') return 'Running';
  if (key === 'queued') return 'Queued';
  if (key === 'pending') return 'Pending';
  if (key === 'idle') return 'Idle';
  if (key === 'completed') return 'Completed';
  if (key === 'failed') return 'Failed';
  if (key === 'cancelled') return 'Cancelled';
  if (key === 'suspended') return 'Suspended';
  return status;
}

/** One row's display label; the id is the fallback when the server sent none. */
function sessionLabel(row: AgentSessionView): string {
  return row.label.trim() || row.id;
}

/**
 * Breadcrumb for the open session: the orchestrator alone for the main row,
 * otherwise `Orchestrator › Sub-agent: <label>` or `Orchestrator › Watcher: <label>`.
 */
export function sessionBreadcrumb(rows: AgentSessionView[], selectedId: string): string {
  const row = rows.find((entry) => entry.id === selectedId);
  if (!row || row.sessionKind === 'main') return 'Orchestrator';
  return `Orchestrator${CRUMB_SEPARATOR}${sessionKindLabel(row.sessionKind)}: ${sessionLabel(row)}`;
}

/**
 * Rows the sibling pills may switch to: same parent as the selected session, or
 * every non-main row when the selection has no parent. The selection is never
 * repeated in its own pill row.
 */
export function sessionSiblings(
  rows: AgentSessionView[],
  selectedId: string
): AgentSessionView[] {
  const selected = rows.find((entry) => entry.id === selectedId);
  const parentId = selected?.parentSessionId ?? null;
  return rows.filter((row) => {
    if (row.id === selectedId) return false;
    if (parentId) return row.parentSessionId === parentId;
    return row.sessionKind !== 'main';
  });
}

/** Only an explicit `read_only` session loses its composer. */
export function sessionIsReadOnly(row: AgentSessionView | undefined): boolean {
  return row?.interactionMode === 'read_only';
}

/** Terminal session lifecycle states never grow more scope events. */
export function sessionIsTerminal(status: string): boolean {
  const key = status.trim().toLowerCase();
  return key === 'completed' || key === 'failed' || key === 'cancelled';
}

/**
 * Watcher profile id carried by a watcher session's `watcher:<id>` owner key,
 * or null for any other session row.
 */
export function sessionWatcherId(row: AgentSessionView | undefined): string | null {
  if (!row || row.sessionKind !== 'watcher') return null;
  const owner = (row.ownerKey ?? '').trim();
  if (!owner.toLowerCase().startsWith('watcher:')) return null;
  const id = owner.slice('watcher:'.length).trim();
  return id || null;
}
