/** Access level for agent tools: full (default) or limited with approvals. */
export type AgentAccess = 'full' | 'limited';

/** localStorage prefix; one access level per project session. */
const ACCESS_KEY_PREFIX = 'fnscope-agent-access:';

/** Anything unknown falls back to full, the documented default. */
export function normalizeAgentAccess(value: unknown): AgentAccess {
  return value === 'limited' ? 'limited' : 'full';
}

/** Stable storage key for one project session. */
export function agentAccessKey(projectKey: string): string {
  return `${ACCESS_KEY_PREFIX}${projectKey}`;
}

/** Reads the saved level, defaulting to full. */
export function loadAgentAccess(projectKey: string): AgentAccess {
  try {
    return normalizeAgentAccess(window.localStorage.getItem(agentAccessKey(projectKey)));
  } catch {
    return 'full';
  }
}

/** Persists the chosen level; storage failures leave the in-memory value. */
export function saveAgentAccess(projectKey: string, access: AgentAccess): void {
  try {
    window.localStorage.setItem(agentAccessKey(projectKey), access);
  } catch {
    // A private-mode browser may refuse storage; the toggle still works this turn.
  }
}
