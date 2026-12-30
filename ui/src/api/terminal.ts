import {
  asString,
  isRecord,
  requestJson,
  requestJsonDetailed,
  requestNoContent,
} from './http';
import type {
  TerminalOutput,
  TerminalOwner,
  TerminalSessionView,
  TerminalStatus,
} from '../types/index';

const TERMINAL_SESSIONS_URL = '/api/terminal/sessions';

function normalizeTerminalOwner(value: unknown): TerminalOwner | null {
  return value === 'user' || value === 'agent' ? value : null;
}

function normalizeTerminalStatus(value: unknown): TerminalStatus | null {
  return value === 'idle' || value === 'running' || value === 'awaiting_input' || value === 'exited'
    ? value
    : null;
}

/** Validates one session row; malformed rows never become tabs. */
export function normalizeTerminalSession(raw: unknown): TerminalSessionView | null {
  if (!isRecord(raw)) return null;
  const id = asString(raw.id).trim();
  const owner = normalizeTerminalOwner(raw.owner);
  const status = normalizeTerminalStatus(raw.status);
  if (!id || !owner || !status) return null;
  const scopeId = asString(raw.scopeId).trim();
  return {
    id,
    title: asString(raw.title, id).trim() || id,
    owner,
    status,
    exitCode:
      typeof raw.exitCode === 'number' && Number.isFinite(raw.exitCode)
        ? raw.exitCode
        : null,
    command: typeof raw.command === 'string' ? raw.command : null,
    ...(scopeId ? { scopeId } : {}),
  };
}

/** Validates the output-tail envelope; a malformed frame never seeds a tab. */
export function normalizeTerminalOutput(
  raw: unknown,
  url = '/api/terminal/output'
): TerminalOutput {
  if (!isRecord(raw) || typeof raw.sessionId !== 'string' || typeof raw.text !== 'string') {
    throw new SyntaxError(`${url} did not return a terminal output tail`);
  }
  const status = normalizeTerminalStatus(raw.status);
  if (!status) throw new SyntaxError(`${url} returned an unknown terminal status`);
  return {
    sessionId: raw.sessionId,
    status,
    exitCode:
      typeof raw.exitCode === 'number' && Number.isFinite(raw.exitCode)
        ? raw.exitCode
        : null,
    command: typeof raw.command === 'string' ? raw.command : null,
    digest: typeof raw.digest === 'string' ? raw.digest : null,
    durationMs:
      typeof raw.durationMs === 'number' && Number.isFinite(raw.durationMs)
        ? raw.durationMs
        : null,
    text: raw.text,
  };
}

/** Lists live PTY sessions; a malformed row is skipped, not rendered. */
export async function listTerminalSessions(signal?: AbortSignal): Promise<TerminalSessionView[]> {
  const raw = await requestJson(TERMINAL_SESSIONS_URL, { signal });
  if (!isRecord(raw) || !Array.isArray(raw.sessions)) {
    throw new SyntaxError('/api/terminal/sessions did not return a session list');
  }
  const sessions = raw.sessions
    .map(normalizeTerminalSession)
    .filter((session): session is TerminalSessionView => session !== null);
  if (raw.sessions.length > 0 && sessions.length === 0) {
    throw new SyntaxError('/api/terminal/sessions returned no usable sessions');
  }
  return sessions;
}

/**
 * Resolves the active scope's canonical root for terminal sessions and the
 * desktop command runner. The server owns the path lookup; ids are whitelisted.
 */
export async function fetchTerminalScopeCwd(
  scopeId: string,
  signal?: AbortSignal
): Promise<string> {
  const raw = await requestJson(
    `/api/terminal/scope-cwd?scopeId=${encodeURIComponent(scopeId)}`,
    { signal }
  );
  if (!isRecord(raw) || typeof raw.cwd !== 'string' || !raw.cwd.trim()) {
    throw new SyntaxError('/api/terminal/scope-cwd did not return a directory');
  }
  return raw.cwd;
}

/** Spawns one user shell or agent command session. */
export async function createTerminalSession(
  payload: {
    owner: TerminalOwner;
    title?: string;
    command?: string;
    cwd?: string;
    scopeId?: string;
    rows?: number;
    cols?: number;
  },
  signal?: AbortSignal
): Promise<TerminalSessionView> {
  const raw = await requestJsonDetailed(TERMINAL_SESSIONS_URL, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload),
    signal,
  });
  const session = normalizeTerminalSession(raw);
  if (!session) throw new SyntaxError('/api/terminal/sessions did not return a session');
  return session;
}

/**
 * Per-session write chain: keystrokes are POSTed one at a time so a slow first
 * request cannot let a later key overtake it. A failed write does not wedge the
 * queue; the caller still sees that write's rejection.
 */
const terminalInputQueues = new Map<string, Promise<void>>();

/** Writes raw bytes, including `\x03` for Ctrl+C, in the order keys arrived. */
export async function writeTerminalInput(
  sessionId: string,
  input: string,
  signal?: AbortSignal
): Promise<void> {
  const previous = terminalInputQueues.get(sessionId) ?? Promise.resolve();
  const write = previous
    .catch(() => undefined)
    .then(() =>
      requestNoContent(`${TERMINAL_SESSIONS_URL}/${encodeURIComponent(sessionId)}/input`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ input }),
        signal,
      })
    );
  terminalInputQueues.set(sessionId, write);
  const settle = () => {
    if (terminalInputQueues.get(sessionId) === write) terminalInputQueues.delete(sessionId);
  };
  write.then(settle, settle);
  await write;
}

/** Keeps the PTY size in step with the visible xterm. */
export async function resizeTerminalSession(
  sessionId: string,
  rows: number,
  cols: number,
  signal?: AbortSignal
): Promise<void> {
  await requestNoContent(
    `${TERMINAL_SESSIONS_URL}/${encodeURIComponent(sessionId)}/resize`,
    {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ rows, cols }),
      signal,
    }
  );
}

/** Reads the ANSI-stripped tail used to seed a reopened tab. */
export async function fetchTerminalOutput(
  sessionId: string,
  lines = 100,
  signal?: AbortSignal
): Promise<TerminalOutput> {
  const url = `${TERMINAL_SESSIONS_URL}/${encodeURIComponent(
    sessionId
  )}/output?lines=${encodeURIComponent(String(lines))}`;
  return normalizeTerminalOutput(await requestJson(url, { signal }), url);
}

/** Kills and removes one session. */
export async function deleteTerminalSession(
  sessionId: string,
  signal?: AbortSignal
): Promise<void> {
  await requestNoContent(`${TERMINAL_SESSIONS_URL}/${encodeURIComponent(sessionId)}`, {
    method: 'DELETE',
    signal,
  });
}

/** Same-origin SSE URL for one session. */
export function terminalSessionStreamUrl(sessionId: string): string {
  return `${TERMINAL_SESSIONS_URL}/${encodeURIComponent(sessionId)}/stream`;
}

/** Decodes the base64 payload of one `output` event into raw PTY bytes. */
export function decodeTerminalBytes(encoded: string): Uint8Array {
  const binary = atob(encoded);
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index += 1) {
    bytes[index] = binary.charCodeAt(index) & 0xff;
  }
  return bytes;
}

export interface TerminalStreamHandlers {
  onOutput: (bytes: Uint8Array) => void;
  onStatus: (status: TerminalStatus, exitCode: number | null) => void;
  /** The server dropped frames; the caller must re-seed instead of ignoring it. */
  onGap?: (missed: number) => void;
}

/**
 * Parses the server's `gap` frame. A malformed frame returns null so a bad
 * payload can never make the caller throw inside an EventSource listener.
 */
export function parseTerminalGap(data: string): number | null {
  try {
    const payload: unknown = JSON.parse(data);
    if (!isRecord(payload)) return null;
    const missed = payload.missed;
    if (typeof missed !== 'number' || !Number.isFinite(missed) || missed < 0) return null;
    return Math.floor(missed);
  } catch {
    return null;
  }
}

/** Opens the live SSE stream; the caller owns and closes the EventSource. */
export function subscribeTerminalSession(
  sessionId: string,
  handlers: TerminalStreamHandlers
): EventSource {
  const source = new EventSource(terminalSessionStreamUrl(sessionId));
  source.addEventListener('output', (event) => {
    const encoded = (event as MessageEvent<string>).data;
    try {
      handlers.onOutput(decodeTerminalBytes(encoded));
    } catch {
      // A malformed frame is dropped; the next frame still renders.
    }
  });
  source.addEventListener('status', (event) => {
    try {
      const payload: unknown = JSON.parse((event as MessageEvent<string>).data);
      if (!isRecord(payload)) return;
      const status = normalizeTerminalStatus(payload.status);
      if (!status) return;
      const exitCode =
        typeof payload.exitCode === 'number' && Number.isFinite(payload.exitCode)
          ? payload.exitCode
          : null;
      handlers.onStatus(status, exitCode);
    } catch {
      // Ignore a malformed status frame; the next one may be valid.
    }
  });
  source.addEventListener('gap', (event) => {
    const missed = parseTerminalGap((event as MessageEvent<string>).data);
    if (missed === null) return;
    handlers.onGap?.(missed);
  });
  return source;
}
