import type { TerminalOutput, TerminalStatus } from '../types/index';

/**
 * Handler logic for the session-aware agent terminal verbs (§27). The App binds
 * this adapter to the HTTP API; tests inject a fake, so the polls and byte-level
 * writes are covered without a browser or a live PTY.
 */
export interface TerminalAgentApi {
  createSession(input: { owner: 'agent'; command: string }): Promise<{ id: string }>;
  readOutput(sessionId: string, lines: number): Promise<TerminalOutput>;
  writeInput(sessionId: string, input: string): Promise<void>;
}

/** The shape every run/send/read handler returns to an action chip. */
export interface TerminalVerbResult {
  status: 'done' | 'awaiting_input' | 'running';
  sessionId: string;
  exitCode?: number;
  digest?: string;
  tail: string;
}

/** Poll cadence for a background agent command; the server owns the real status. */
export const TERMINAL_POLL_MS = 150;
/** A background run waits 30 s by default and never longer than two minutes. */
export const TERMINAL_RUN_DEFAULT_MS = 30_000;
export const TERMINAL_RUN_MAX_MS = 120_000;
/** Quiet window after writing into an existing PTY before reading its tail. */
export const TERMINAL_TARGET_WAIT_MS = 400;

/** Read window transmitted to the output route; the route caps at 100 as well. */
export const TERMINAL_READ_DEFAULT_LINES = 25;
export const TERMINAL_READ_MAX_LINES = 100;

/** Clock and delay seams so timeout tests never sleep for real. */
export interface TerminalTiming {
  now(): number;
  sleep(ms: number): Promise<void>;
  pollMs: number;
  targetWaitMs: number;
}

const DEFAULT_TIMING: TerminalTiming = {
  now: () => Date.now(),
  sleep: (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
  pollMs: TERMINAL_POLL_MS,
  targetWaitMs: TERMINAL_TARGET_WAIT_MS,
};

/** Bounded run timeout; a missing or malformed value means the 30 s default. */
export function clampRunTimeout(value: unknown): number {
  if (typeof value !== 'number' || !Number.isFinite(value)) return TERMINAL_RUN_DEFAULT_MS;
  return Math.min(Math.max(Math.round(value), 1_000), TERMINAL_RUN_MAX_MS);
}

/** Read window; mirrors the route's default and cap so the chip is predictable. */
export function clampReadLines(value: unknown): number {
  if (typeof value !== 'number' || !Number.isFinite(value)) {
    return TERMINAL_READ_DEFAULT_LINES;
  }
  return Math.min(
    Math.max(Math.round(value), 1),
    TERMINAL_READ_MAX_LINES
  );
}

/** Collapses the four PTY states into what the run/send verbs can report. */
export function terminalOutcomeStatus(status: TerminalStatus): TerminalVerbResult['status'] {
  if (status === 'exited') return 'done';
  if (status === 'awaiting_input') return 'awaiting_input';
  return 'running';
}

/**
 * Bounded prompt heuristic for a run that reached its timeout without exiting.
 * Exit is always authoritative; this only labels a still-live session for `send`.
 */
const TERMINAL_PROMPT_RE = /(password|continue|\[y\/n\]|\(y\/n\)|press any key|>\s*$)/i;

/** Classifies a timed-out run's tail; never used to kill or close the session. */
export function terminalTimeoutStatus(tail: string): 'awaiting_input' | 'running' {
  return TERMINAL_PROMPT_RE.test(tail) ? 'awaiting_input' : 'running';
}

/** One ANSI-stripped read, shaped exactly like a terminal verb result. */
export async function readTerminalResult(
  api: TerminalAgentApi,
  sessionId: string,
  lines: number
): Promise<TerminalVerbResult> {
  const output = await api.readOutput(sessionId, lines);
  return {
    status: terminalOutcomeStatus(output.status),
    sessionId,
    ...(output.exitCode === null ? {} : { exitCode: output.exitCode }),
    ...(output.digest ? { digest: output.digest } : {}),
    tail: output.text,
  };
}

/** Reads the tail with the §27 clamp, whether or not the caller passed `lines`. */
export function readTerminalTail(
  api: TerminalAgentApi,
  sessionId: string,
  lines?: unknown
): Promise<TerminalVerbResult> {
  return readTerminalResult(api, sessionId, clampReadLines(lines));
}

/** Arguments accepted by `terminal.run`; the bus has already type-checked them. */
export interface TerminalRunArgs {
  command: unknown;
  sessionId?: unknown;
  timeoutMs?: unknown;
}

/**
 * Runs one command: a new agent session is polled to exit or timeout, while a
 * targeted run writes `command + "\r"` into the existing shell and reads back.
 * No path here touches tab selection or xterm focus.
 */
export async function runTerminalCommand(
  api: TerminalAgentApi,
  args: TerminalRunArgs,
  timing: Partial<TerminalTiming> = {}
): Promise<TerminalVerbResult> {
  const command = String(args.command);
  const target =
    typeof args.sessionId === 'string' ? args.sessionId.trim() : '';
  const clock: TerminalTiming = { ...DEFAULT_TIMING, ...timing };

  if (target) {
    // Targeted runs write the same bytes the user would type; no focus change.
    await api.writeInput(target, `${command}\r`);
    await clock.sleep(clock.targetWaitMs);
    return readTerminalResult(api, target, TERMINAL_READ_DEFAULT_LINES);
  }

  const timeoutMs = clampRunTimeout(args.timeoutMs);
  const created = await api.createSession({ owner: 'agent', command });
  const deadline = clock.now() + timeoutMs;
  let result = await readTerminalResult(api, created.id, TERMINAL_READ_DEFAULT_LINES);
  while (result.status !== 'done' && clock.now() < deadline) {
    await clock.sleep(Math.min(clock.pollMs, Math.max(0, deadline - clock.now())));
    result = await readTerminalResult(api, created.id, TERMINAL_READ_DEFAULT_LINES);
  }
  // Exit is authoritative; a timeout is classified from the tail so the
  // operator can inspect it with terminal.read or take over in the panel.
  if (result.status === 'done') return result;
  return { ...result, status: terminalTimeoutStatus(result.tail) };
}

/** Arguments accepted by `terminal.send`; bytes are written verbatim. */
export interface TerminalSendArgs {
  sessionId: unknown;
  input: unknown;
}

/**
 * Writes the exact input with no newline, waits out the quiet window and reads
 * the tail. The bus Allow click is the consent; this helper never adds bytes.
 */
export async function sendTerminalBytes(
  api: TerminalAgentApi,
  args: TerminalSendArgs,
  timing: Partial<TerminalTiming> = {}
): Promise<TerminalVerbResult> {
  const sessionId = String(args.sessionId);
  const input = String(args.input);
  const clock: TerminalTiming = { ...DEFAULT_TIMING, ...timing };
  await api.writeInput(sessionId, input);
  await clock.sleep(clock.targetWaitMs);
  return readTerminalResult(api, sessionId, TERMINAL_READ_DEFAULT_LINES);
}
