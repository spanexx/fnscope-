/** Pure grouping for parked restart turns so duplicate rows render as one card. */

export interface SuspendedTurnLike {
  id: string;
  ownerKind: string;
  ownerKey: string;
  checkpointSummary?: string | null;
  resumeMode?: string;
}

export interface SuspendedTurnGroup<T extends SuspendedTurnLike = SuspendedTurnLike> {
  /** Stable conversation/mode key used for React keys and dedupe. */
  key: string;
  /** Newest row first; the first entry owns the visible Resume/Discard id. */
  turns: T[];
  primary: T;
}

/** Collapses duplicate parked rows for the same conversation and resume mode. */
export function groupSuspendedTurns<T extends SuspendedTurnLike>(rows: readonly T[]): SuspendedTurnGroup<T>[] {
  const groups = new Map<string, T[]>();
  for (const row of rows) {
    const key = `${row.ownerKind}:${row.ownerKey}:${row.resumeMode ?? 'confirm_then_continue'}`;
    const list = groups.get(key);
    if (list) list.push(row);
    else groups.set(key, [row]);
  }
  return [...groups.entries()].map(([key, turns]) => ({
    key,
    turns,
    primary: turns[0],
  }));
}
