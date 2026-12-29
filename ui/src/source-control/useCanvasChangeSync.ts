import React, { useCallback, useEffect } from 'react';
import { reviewProjectChanges } from '../api';
import type { ScopeDescriptor } from '../types/index';
import type { ChangeMark } from './changeFeed';

type ChangeMap = Map<string, ChangeMark>;

/**
 * Bridges canvas change badges with Source Control reviews: canvas popover
 * review/clear updates both maps, and an editor/source-control Accept event
 * clears the matching function ids from the canvas map.
 */
export function useCanvasChangeSync(
  scope: ScopeDescriptor | null,
  setRecentChanges: React.Dispatch<React.SetStateAction<ChangeMap>>,
  push: (message: string, tone: 'info' | 'error' | 'ok') => void
) {
  useEffect(() => {
    const onReviewed = (event: Event) => {
      const detail = (event as CustomEvent<{ functionIds?: string[]; all?: boolean }>).detail;
      if (detail?.all) {
        setRecentChanges(new Map());
        return;
      }
      const ids = new Set(detail?.functionIds ?? []);
      if (!ids.size) return;
      setRecentChanges((current) => {
        let changed = false;
        const next = new Map(current);
        for (const id of ids) {
          if (next.delete(id)) changed = true;
        }
        return changed ? next : current;
      });
    };
    window.addEventListener('fnscope:source-control-reviewed', onReviewed);
    return () => window.removeEventListener('fnscope:source-control-reviewed', onReviewed);
  }, [setRecentChanges]);

  const reviewChange = useCallback(
    (functionId: string) => {
      if (!scope) return;
      void reviewProjectChanges(scope, { functionIds: [functionId] })
        .then(() => {
          setRecentChanges((current) => {
            if (!current.has(functionId)) return current;
            const next = new Map(current);
            next.delete(functionId);
            return next;
          });
          window.dispatchEvent(new CustomEvent('fnscope:source-control-changed'));
        })
        .catch((error: unknown) => push(error instanceof Error ? error.message : String(error), 'error'));
    },
    [scope, setRecentChanges, push]
  );

  const clearChanges = useCallback(() => {
    if (!scope) return;
    void reviewProjectChanges(scope, { all: true })
      .then(() => {
        setRecentChanges(new Map());
        window.dispatchEvent(new CustomEvent('fnscope:source-control-changed'));
      })
      .catch((error: unknown) => push(error instanceof Error ? error.message : String(error), 'error'));
  }, [scope, setRecentChanges, push]);

  return { reviewChange, clearChanges };
}
