import { useEffect, type RefObject } from 'react';

/** Bridges File/Edit menu commands to the mounted editor's save, save-as and quote refs. */
export function useEditorMenuBridge(
  saveRef: RefObject<() => void>,
  quoteRef: RefObject<() => void>,
  saveAsRef?: RefObject<() => void>
): void {
  useEffect(() => {
    const onMenu = (event: Event) => {
      const detail = (event as CustomEvent).detail;
      if (detail === 'save') saveRef.current();
      else if (detail === 'save-as') saveAsRef?.current();
      else if (detail === 'quote') quoteRef.current();
    };
    window.addEventListener('fnscope:editor-menu', onMenu);
    return () => window.removeEventListener('fnscope:editor-menu', onMenu);
  }, [saveRef, quoteRef, saveAsRef]);
}
