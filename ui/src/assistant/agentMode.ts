/**
 * Per-project agent mode (Build/Plan) persistence. The composer draft already
 * stores it per scope; this project-level key makes a switch reload-proof even
 * immediately after toggling, before the debounced draft write lands.
 */

export type AgentMode = 'plan' | 'build';

const MODE_PREFIX = 'fnscope-agent-mode:';

/** Unknown values fall back to Build, the documented default. */
export function normalizeAgentMode(value: unknown): AgentMode {
  return value === 'plan' ? 'plan' : 'build';
}

/** Stable storage key for one project. */
export function agentModeKey(projectKey: string): string {
  return `${MODE_PREFIX}${projectKey}`;
}

/** Reads the saved agent mode for this project, defaulting to build. */
export function loadAgentMode(projectKey: string): AgentMode {
  if (!projectKey || typeof window === 'undefined') return 'build';
  try {
    return normalizeAgentMode(window.localStorage.getItem(agentModeKey(projectKey)));
  } catch {
    return 'build';
  }
}

/** Persists the chosen agent mode immediately; storage failures keep memory state. */
export function saveAgentMode(projectKey: string, mode: AgentMode): void {
  if (!projectKey || typeof window === 'undefined') return;
  try {
    window.localStorage.setItem(agentModeKey(projectKey), normalizeAgentMode(mode));
  } catch {
    // A private-mode browser may refuse storage; the live mode still works.
  }
}
