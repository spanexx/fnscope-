import { useCallback, useEffect, useRef, useState } from 'react';
import { fetchSourceControl, reviewSourceControl } from './sourceControlApi';
import type { ScopeDescriptor, SourceControlResponse } from '../types/index';

export const EMPTY_SOURCE_CONTROL: SourceControlResponse = {
  events: [],
  changes: [],
  artifacts: [],
  counts: { changedFiles: 0, changedBlueprints: 0, pending: 0, total: 0 },
};

/**
 * Owns the unified Source Control fetch and review actions for the active scope.
 * It refreshes on workspace and context-library events so the status-bar badge
 * stays current even while the drawer is closed.
 */
export function useSourceControl(scope: ScopeDescriptor | null) {
  const [data, setData] = useState<SourceControlResponse>(EMPTY_SOURCE_CONTROL);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const request = useRef(0);

  const reload = useCallback(async () => {
    const ticket = ++request.current;
    if (!scope || scope.compatibility) {
      setData(EMPTY_SOURCE_CONTROL);
      setError(null);
      setLoading(false);
      return;
    }
    setLoading(true);
    try {
      const next = await fetchSourceControl(scope);
      if (request.current !== ticket) return;
      setData(next);
      setError(null);
    } catch (caught) {
      if (request.current !== ticket) return;
      setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      if (request.current === ticket) setLoading(false);
    }
  }, [scope]);

  useEffect(() => {
    setData(EMPTY_SOURCE_CONTROL);
    setError(null);
    void reload();
  }, [reload]);

  useEffect(() => {
    const refresh = () => void reload();
    window.addEventListener('fnscope:workspace-changed', refresh);
    window.addEventListener('fnscope:context-library-changed', refresh);
    window.addEventListener('fnscope:source-control-changed', refresh);
    return () => {
      window.removeEventListener('fnscope:workspace-changed', refresh);
      window.removeEventListener('fnscope:context-library-changed', refresh);
      window.removeEventListener('fnscope:source-control-changed', refresh);
    };
  }, [reload]);

  const review = useCallback(
    async (body: { artifactIds?: string[]; functionIds?: string[]; all?: boolean }) => {
      if (!scope || scope.compatibility) return;
      try {
        await reviewSourceControl(scope, body);
        await reload();
      } catch (caught) {
        setError(caught instanceof Error ? caught.message : String(caught));
      }
    },
    [scope, reload]
  );

  return { data, loading, error, reload, review };
}
