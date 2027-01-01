import { useCallback, useEffect, useMemo, useState } from 'react';
import type { ScopeDescriptor } from '../types/index';
import { SOURCE_CONTROL_TOGGLE_EVENT } from '../state/shortcutEvents';
import { sourceControlModel, type SourceControlFocus } from './sourceControlModel';
import { useSourceControl } from './useSourceControl';

/**
 * Owns the drawer open/focus state and the status-bar props for the active scope,
 * keeping App.tsx free of Source Control bookkeeping.
 */
export function useSourceControlHost(scope: ScopeDescriptor | null) {
  const sourceControl = useSourceControl(scope);
  const [open, setOpen] = useState(false);
  const [focus, setFocus] = useState<SourceControlFocus | null>(null);
  const pending = useMemo(
    () => sourceControlModel(sourceControl.data).pending,
    [sourceControl.data]
  );
  const reload = sourceControl.reload;
  const review = sourceControl.review;
  const openFile = useCallback(
    (filePath: string) => {
      setFocus({ kind: 'file', id: filePath });
      setOpen(true);
      void reload();
    },
    [reload]
  );
  const toggle = useCallback(() => {
    setOpen((current) => {
      if (!current) {
        setFocus(null);
        void reload();
      }
      return !current;
    });
  }, [reload]);
  const close = useCallback(() => {
    setOpen(false);
    setFocus(null);
  }, []);
  useEffect(() => {
    const onToggle = () => {
      if (scope) toggle();
    };
    window.addEventListener(SOURCE_CONTROL_TOGGLE_EVENT, onToggle);
    return () => window.removeEventListener(SOURCE_CONTROL_TOGGLE_EVENT, onToggle);
  }, [scope, toggle]);
  const stripProps = useMemo(
    () => ({
      sourceControlCount: pending,
      sourceControlOpen: open,
      onOpenSourceControl: toggle,
    }),
    [pending, open, toggle]
  );
  return {
    ...sourceControl,
    open,
    focus,
    pending,
    openFile,
    toggle,
    close,
    stripProps,
    reviewArtifact: (id: string) => void review({ artifactIds: [id] }),
    reviewFile: (functionIds: string[]) => {
      void review({ functionIds }).then(() => {
        window.dispatchEvent(
          new CustomEvent('fnscope:source-control-reviewed', { detail: { functionIds } })
        );
      });
    },
  };
}

export type SourceControlHostController = ReturnType<typeof useSourceControlHost>;
