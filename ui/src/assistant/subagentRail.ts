/**
 * Pure projection for the left rail's read-only Active subagents card.
 * Inputs are session rows plus turn child-scope traces; output is a bounded,
 * sorted list of active subagent rows. No React or DOM access lives here.
 */

/** Height ceiling shared with the rail section's Tailwind max-height class. */
export const SUBAGENT_RAIL_MAX_HEIGHT_PX = 184;
/** Hard row bound so the rail section stays compact even before scrolling. */
export const SUBAGENT_RAIL_MAX_ROWS = 8;

/** Minimal session shape the rail reads; compatible with AgentSessionView. */
export interface SubagentSessionLike {
  id: string;
  sessionKind: string;
  status: string;
  label?: string;
  eventScopeId?: string;
  parentSessionId?: string | null;
  updatedAt?: string;
  createdAt?: string;
}

/** Minimal event shape used to summarize child-scope progress. */
export interface SubagentEventLike {
  kind?: string;
  payload?: Record<string, unknown>;
  createdAt?: string;
}

/** Minimal turn shape exposing child scopes and delegation observations. */
export interface SubagentTurnLike {
  events?: readonly SubagentEventLike[] | null;
  childScopes?: Record<string, readonly SubagentEventLike[]> | null;
}

/** One active subagent row rendered by the rail. */
export interface SubagentRailRow {
  id: string;
  name: string;
  status: string;
  scopeId: string;
  detail: string;
  updatedAt: string;
}

/** Bounded active-row projection plus the counts the rail header needs. */
export interface SubagentRailSummary {
  visible: SubagentRailRow[];
  activeCount: number;
  hiddenCount: number;
  totalCount: number;
  inactiveCount: number;
  hasSubagents: boolean;
  maxHeightPx: number;
  maxRows: number;
}

const ACTIVE_STATUSES = new Set(['running', 'queued', 'working', 'active', 'pending']);

function clean(value: unknown): string {
  return typeof value === 'string' ? value.trim() : '';
}

function normalizedStatus(value: unknown): string {
  return clean(value).toLowerCase() || 'idle';
}

function isActiveStatus(status: string): boolean {
  return ACTIVE_STATUSES.has(status);
}

function statusRank(status: string): number {
  if (status === 'running' || status === 'working' || status === 'active') return 0;
  if (status === 'queued' || status === 'pending') return 1;
  return 2;
}

function eventDetail(event: SubagentEventLike): string {
  const payload =
    typeof event.payload === 'object' && event.payload !== null ? event.payload : {};
  return (
    clean(payload.summary) ||
    clean(payload.label) ||
    clean(payload.command) ||
    clean(payload.tool) ||
    clean(event.kind)
  );
}

function childActivity(turns: readonly SubagentTurnLike[]): Map<string, string> {
  const activity = new Map<string, string>();
  for (const turn of turns) {
    if (!turn) continue;
    const childScopes = turn.childScopes ?? {};
    for (const [scopeId, events] of Object.entries(childScopes)) {
      if (!scopeId || !Array.isArray(events)) continue;
      for (let index = events.length - 1; index >= 0; index -= 1) {
        const detail = eventDetail(events[index]);
        if (detail) {
          activity.set(scopeId, detail);
          break;
        }
      }
    }
    for (const event of turn.events ?? []) {
      const payload =
        typeof event?.payload === 'object' && event.payload !== null ? event.payload : {};
      const scopeId = clean(payload.childScopeId);
      if (!scopeId) continue;
      const detail =
        clean(payload.summary) || clean(payload.label) || clean(event.kind);
      if (detail) activity.set(scopeId, detail);
    }
  }
  return activity;
}

function rowFor(session: SubagentSessionLike, activity: Map<string, string>): SubagentRailRow {
  const status = normalizedStatus(session.status);
  const scopeId = clean(session.eventScopeId);
  const name = clean(session.label) || clean(session.id);
  const detail = (scopeId ? activity.get(scopeId) : '') || '';
  return {
    id: clean(session.id),
    name,
    status,
    scopeId,
    detail,
    updatedAt: clean(session.updatedAt) || clean(session.createdAt),
  };
}

/** Active (running/queued) subagent rows sorted most urgent then most recent. */
export function activeSubagentRows(
  sessions: readonly SubagentSessionLike[],
  turns: readonly SubagentTurnLike[] = []
): SubagentRailRow[] {
  const activity = childActivity(turns);
  return sessions
    .filter((session) => session && session.sessionKind === 'subagent')
    .map((session) => rowFor(session, activity))
    .filter((row) => row.id && isActiveStatus(row.status))
    .sort((left, right) => {
      const rank = statusRank(left.status) - statusRank(right.status);
      if (rank !== 0) return rank;
      if (left.updatedAt !== right.updatedAt) return right.updatedAt.localeCompare(left.updatedAt);
      return left.name.localeCompare(right.name) || left.id.localeCompare(right.id);
    });
}

/** Projects session rows and turn traces into the bounded rail card summary. */
export function subagentRailSummary(
  sessions: readonly SubagentSessionLike[],
  turns: readonly SubagentTurnLike[] = [],
  maxRows: number = SUBAGENT_RAIL_MAX_ROWS
): SubagentRailSummary {
  const subagents = sessions.filter(
    (session) => session && session.sessionKind === 'subagent' && clean(session.id)
  );
  const active = activeSubagentRows(subagents, turns);
  const limit = Math.max(1, Math.floor(maxRows));
  const visible = active.slice(0, limit);
  return {
    visible,
    activeCount: active.length,
    hiddenCount: Math.max(0, active.length - visible.length),
    totalCount: subagents.length,
    inactiveCount: Math.max(0, subagents.length - active.length),
    hasSubagents: subagents.length > 0,
    maxHeightPx: SUBAGENT_RAIL_MAX_HEIGHT_PX,
    maxRows: limit,
  };
}
