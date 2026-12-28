/** HTTP binding for the terminal agent verbs shared with the App UI bridge. */
import {
  createTerminalSession,
  fetchTerminalOutput,
  writeTerminalInput,
} from '../api';
import type { TerminalAgentApi } from './agent';

export const terminalAgentApi: TerminalAgentApi = {
  createSession: ({ owner, command }) => createTerminalSession({ owner, command }),
  readOutput: (sessionId, lines) => fetchTerminalOutput(sessionId, lines),
  writeInput: (sessionId, input) => writeTerminalInput(sessionId, input),
};
