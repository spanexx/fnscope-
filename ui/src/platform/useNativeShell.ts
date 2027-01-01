import { useEffect, useRef } from 'react';
import {
  desktopInvoke,
  listenNativeMenuCommands,
  listenNativeOpenPath,
} from './desktop';
import { runNativeMenuCommand, type NativeMenuActions } from './nativeCommands';

interface NativeShellOptions {
  /** Main desktop window only; browser and panel windows stay untouched. */
  enabled: boolean;
  /** `<project> — fnscope` title tracked from the active folder label. */
  title: string;
  onOpenPath: (path: string) => void | Promise<void>;
  actions: NativeMenuActions;
}

/** Subscribes the desktop UI to native menu commands, OS-opened paths and window title. */
export function useNativeShell({ enabled, title, onOpenPath, actions }: NativeShellOptions): void {
  const actionsRef = useRef(actions);
  actionsRef.current = actions;
  const openPathRef = useRef(onOpenPath);
  openPathRef.current = onOpenPath;

  useEffect(() => {
    if (!enabled) return;
    const nextTitle = title.trim() || 'fnscope';
    document.title = nextTitle;
    void desktopInvoke('set_main_window_title', { title: nextTitle }).catch(() => {});
  }, [enabled, title]);

  useEffect(() => {
    if (!enabled) return undefined;
    let disposed = false;
    let disposeMenu: (() => void) | null = null;
    let disposePath: (() => void) | null = null;
    void listenNativeMenuCommands((command) => {
      runNativeMenuCommand(command, actionsRef.current);
    }).then((dispose) => {
      if (disposed) dispose();
      else disposeMenu = dispose;
    });
    void listenNativeOpenPath((path) => {
      void openPathRef.current(path);
    }).then((dispose) => {
      if (disposed) dispose();
      else disposePath = dispose;
    });
    void desktopInvoke<string | null>('take_pending_open_path')
      .then((path) => {
        if (!disposed && typeof path === 'string' && path.trim()) {
          void openPathRef.current(path);
        }
      })
      .catch(() => {});
    return () => {
      disposed = true;
      disposeMenu?.();
      disposePath?.();
    };
  }, [enabled]);
}
