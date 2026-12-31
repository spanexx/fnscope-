import type { ScopeDescriptor } from '../types/core';

/** Detached API workspace scope target parsed from the pop-out URL. */
export interface ApiWorkspaceScopeTarget {
  scopeId: string;
  scopeLabel: string;
}

function syntheticScope(target: ApiWorkspaceScopeTarget): ScopeDescriptor {
  const id = target.scopeId.trim() || 'api-workspace';
  const label = target.scopeLabel.trim() || id;
  return {
    id,
    label,
    note: '',
    rootDir: '',
    functionCount: 0,
    fileCount: 0,
    languages: [],
    available: true,
    invokeMode: null,
    defaultFunctionId: null,
    compatibility: false,
    removable: false,
  };
}

/**
 * Resolve the API workspace scope descriptor from the live scope list. A
 * missing match falls back to a safe synthetic descriptor so assistant
 * providers can mount in a detached window while the list loads or fails.
 */
export function resolveApiWorkspaceScope(
  target: ApiWorkspaceScopeTarget,
  scopes: readonly ScopeDescriptor[] | null | undefined
): ScopeDescriptor {
  const id = target.scopeId.trim();
  const match = id && scopes ? scopes.find((scope) => scope.id === id) : undefined;
  return match ?? syntheticScope(target);
}
