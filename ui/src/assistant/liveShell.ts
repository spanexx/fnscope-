/**
 * Pure matching between an assistant shell row and the shared PTY session the
 * server created for it. DOM-free so the matching rules stay testable without
 * polling a browser or a live terminal.
 */
import type { TerminalSessionView } from '../types/index';

/** One minimal session shape used by the matcher. */
export type LiveShellSession = Pick<
  TerminalSessionView,
  'id' | 'owner' | 'command' | 'status'
>;

/**
 * Finds the agent session backing a running shell command. A truncated label
 * (OpenCode clips long commands with an ellipsis) matches by prefix; a live
 * session wins over an older exited one with the same command.
 */
export function findLiveShellSession(
  sessions: readonly LiveShellSession[],
  command: string,
  targetId?: string | null
): string | null {
  const wanted = targetId?.trim() || '';
  if (wanted) return wanted;
  const normalized = command.trim();
  if (!normalized) return null;
  const prefix = normalized.endsWith('\u2026')
    ? normalized.slice(0, -1).trimEnd()
    : '';
  const matches = sessions.filter((session) => {
    if (session.owner !== 'agent') return false;
    const sessionCommand = (session.command ?? '').trim();
    if (!sessionCommand) return false;
    return (
      sessionCommand === normalized ||
      (Boolean(prefix) && sessionCommand.startsWith(prefix))
    );
  });
  if (!matches.length) return null;
  const live = matches.filter((session) => session.status !== 'exited');
  return (live[live.length - 1] ?? matches[matches.length - 1]).id;
}
