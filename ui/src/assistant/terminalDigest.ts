/** Reads the active PTY tail for the next assistant turn. */
import { fetchTerminalOutput } from '../api';
import { getUiState } from '../state/uiState';

/** The digest is a tail, not a file dump; the server trims further by budget. */
export const MAX_TERMINAL_DIGEST_CHARS = 4000;

/**
 * Reads the active PTY tail. A missing session or a failing route simply means
 * no digest; it must never block the question.
 */
export async function activeTerminalDigest(): Promise<string | undefined> {
  const sessionId = getUiState().terminalSessionId;
  if (!sessionId) return undefined;
  try {
    const output = await fetchTerminalOutput(sessionId, 40);
    const pulled = output.digest && output.digest.trim() ? output.digest : output.text;
    const text = pulled.trim();
    if (!text) return undefined;
    return text.slice(-MAX_TERMINAL_DIGEST_CHARS);
  } catch {
    return undefined;
  }
}
