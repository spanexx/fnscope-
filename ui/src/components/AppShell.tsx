import React, { useEffect, useRef, useState } from 'react';
import { setInert } from '../state/focus';
import { useMediaQuery } from '../state/useMediaQuery';
import { useFocusTrap } from '../state/useFocusTrap';
import {
  ASSISTANT_DEFAULT,
  ASSISTANT_MAX,
  ASSISTANT_MIN,
} from '../state/uiState';

interface AppShellProps {
  topBar: React.ReactNode;
  sidebar: React.ReactNode;
  canvas: React.ReactNode;
  assistant: React.ReactNode;
  drawer: React.ReactNode;
  /** Optional slim toolbar above the drawer body (panel launch controls). */
  drawerActions?: React.ReactNode;
  provenance: React.ReactNode;
  /** Slim footer owned by detached panel windows; null in the main window. */
  statusBar?: React.ReactNode;
  terminal: React.ReactNode;
  sidebarOpen: boolean;
  sidebarWidth: number;
  onSidebarWidthChange: (width: number) => void;
  assistantOpen: boolean;
  /** Right dock width, dragged from its outer (left) edge like the explorer. */
  assistantWidth: number;
  onAssistantWidthChange: (width: number) => void;
  drawerOpen: boolean;
  drawerExpanded: boolean;
  onCloseSidebar: () => void;
  onCloseDrawer: () => void;
}

/**
 * Layout and focus boundaries only: resizable sidebar and assistant dock, canvas,
 * drawer, terminal and provenance footer. Below 1180px the drawer is modal;
 * below 980px the sidebar is modal. Closed panels stay mounted but inert.
 */
export default function AppShell({
  topBar,
  sidebar,
  canvas,
  assistant,
  drawer,
  drawerActions,
  provenance,
  statusBar = null,
  terminal,
  sidebarOpen,
  sidebarWidth,
  onSidebarWidthChange,
  assistantOpen,
  assistantWidth,
  onAssistantWidthChange,
  drawerOpen,
  drawerExpanded,
  onCloseSidebar,
  onCloseDrawer,
}: AppShellProps) {
  const overlayDrawer = useMediaQuery('(max-width: 1179px)');
  const overlaySidebar = useMediaQuery('(max-width: 979px)');
  const sidebarRef = useRef<HTMLElement>(null);
  const drawerRef = useRef<HTMLElement>(null);
  const mainRef = useRef<HTMLElement>(null);
  const resizeRef = useRef<{ startX: number; startWidth: number } | null>(null);
  const assistantResizeRef = useRef<{ startX: number; startWidth: number } | null>(null);
  const drawerResizeRef = useRef<{ startX: number; startWidth: number } | null>(null);
  const [drawerWidth, setDrawerWidth] = useState<number | null>(null);

  useFocusTrap(drawerRef, drawerOpen && overlayDrawer, onCloseDrawer, {
    initialFocus: true,
    restoreFocus: true,
  });

  useEffect(() => {
    const drawerModal = drawerOpen && overlayDrawer;
    const sidebarModal = sidebarOpen && overlaySidebar;
    setInert(mainRef.current, drawerModal || sidebarModal);
    setInert(sidebarRef.current, !sidebarOpen || drawerModal);
    setInert(drawerRef.current, !drawerOpen);
  }, [drawerOpen, overlayDrawer, sidebarOpen, overlaySidebar]);

  const startResize = (event: React.PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    resizeRef.current = { startX: event.clientX, startWidth: sidebarWidth };
    event.currentTarget.setPointerCapture(event.pointerId);
    event.preventDefault();
  };

  const moveResize = (event: React.PointerEvent<HTMLDivElement>) => {
    const resize = resizeRef.current;
    if (!resize) return;
    onSidebarWidthChange(resize.startWidth + event.clientX - resize.startX);
  };

  const endResize = (event: React.PointerEvent<HTMLDivElement>) => {
    resizeRef.current = null;
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
  };

  const keyResize = (event: React.KeyboardEvent<HTMLDivElement>) => {
    if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
    event.preventDefault();
    onSidebarWidthChange(sidebarWidth + (event.key === 'ArrowRight' ? 16 : -16));
  };

  // The dock sits on the right, so a drag to the left widens it.
  const startAssistantResize = (event: React.PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    assistantResizeRef.current = { startX: event.clientX, startWidth: assistantWidth };
    event.currentTarget.setPointerCapture(event.pointerId);
    event.preventDefault();
  };

  const moveAssistantResize = (event: React.PointerEvent<HTMLDivElement>) => {
    const resize = assistantResizeRef.current;
    if (!resize) return;
    onAssistantWidthChange(resize.startWidth + resize.startX - event.clientX);
  };

  const endAssistantResize = (event: React.PointerEvent<HTMLDivElement>) => {
    assistantResizeRef.current = null;
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
  };

  const keyAssistantResize = (event: React.KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'Home') {
      event.preventDefault();
      onAssistantWidthChange(ASSISTANT_MIN);
      return;
    }
    if (event.key === 'End') {
      event.preventDefault();
      onAssistantWidthChange(ASSISTANT_MAX);
      return;
    }
    if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
    event.preventDefault();
    onAssistantWidthChange(assistantWidth + (event.key === 'ArrowLeft' ? 16 : -16));
  };

  const resetAssistantWidth = () => onAssistantWidthChange(ASSISTANT_DEFAULT);

  const clampDrawer = (value: number) => {
    const max = Math.min(1100, Math.max(320, window.innerWidth - 360));
    return Math.min(max, Math.max(280, Math.round(value)));
  };

  const startDrawerResize = (event: React.PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    const width = drawerRef.current?.getBoundingClientRect().width ?? 320;
    drawerResizeRef.current = { startX: event.clientX, startWidth: width };
    event.currentTarget.setPointerCapture(event.pointerId);
    event.preventDefault();
  };

  const moveDrawerResize = (event: React.PointerEvent<HTMLDivElement>) => {
    const resize = drawerResizeRef.current;
    if (!resize) return;
    setDrawerWidth(clampDrawer(resize.startWidth + resize.startX - event.clientX));
  };

  const endDrawerResize = (event: React.PointerEvent<HTMLDivElement>) => {
    drawerResizeRef.current = null;
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
  };

  const keyDrawerResize = (event: React.KeyboardEvent<HTMLDivElement>) => {
    if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
    event.preventDefault();
    const current = drawerWidth ?? drawerRef.current?.getBoundingClientRect().width ?? 320;
    setDrawerWidth(clampDrawer(current + (event.key === 'ArrowLeft' ? 24 : -24)));
  };

  return (
    <div className="ws-shell">
      <a href="#fnscope-canvas" className="ws-skip-link">
        Skip to canvas
      </a>
      {topBar}

      <div className="ws-body">
        {overlaySidebar && sidebarOpen ? (
          <button
            type="button"
            className="ws-backdrop ws-backdrop-sidebar"
            aria-label="Close explorer"
            onClick={onCloseSidebar}
          />
        ) : null}

        <aside
          id="fnscope-sidebar"
          ref={sidebarRef}
          aria-label="Explorer"
          className="ws-sidebar"
          data-open={sidebarOpen ? 'true' : 'false'}
          aria-hidden={!sidebarOpen}
          style={{ '--ws-sidebar-width': `${sidebarWidth}px` } as React.CSSProperties}
        >
          <div className="ws-sidebar-inner">{sidebar}</div>
        </aside>

        {sidebarOpen && !overlaySidebar ? (
          <div
            className="ws-sidebar-resizer"
            role="separator"
            aria-orientation="vertical"
            aria-label="Resize explorer"
            aria-valuemin={220}
            aria-valuemax={480}
            aria-valuenow={sidebarWidth}
            tabIndex={0}
            onPointerDown={startResize}
            onPointerMove={moveResize}
            onPointerUp={endResize}
            onPointerCancel={endResize}
            onKeyDown={keyResize}
          />
        ) : null}

        <main id="fnscope-canvas" ref={mainRef} tabIndex={-1} className="ws-canvas">
          {canvas}
        </main>

        {assistantOpen && !overlayDrawer ? (
          <div
            className="ws-assistant-resizer"
            role="separator"
            aria-orientation="vertical"
            aria-label="Resize assistant"
            aria-valuemin={ASSISTANT_MIN}
            aria-valuemax={ASSISTANT_MAX}
            aria-valuenow={assistantWidth}
            tabIndex={0}
            onPointerDown={startAssistantResize}
            onPointerMove={moveAssistantResize}
            onPointerUp={endAssistantResize}
            onPointerCancel={endAssistantResize}
            onDoubleClick={resetAssistantWidth}
            onKeyDown={keyAssistantResize}
          />
        ) : null}

        <aside
          id="fnscope-assistant-dock"
          aria-label="Assistant"
          className="ws-assistant-dock"
          data-open={assistantOpen ? 'true' : 'false'}
          aria-hidden={!assistantOpen}
          style={{ '--ws-assistant-width': `${assistantWidth}px` } as React.CSSProperties}
        >
          {assistant}
        </aside>

        {overlayDrawer && drawerOpen ? (
          <button
            type="button"
            className="ws-backdrop ws-backdrop-drawer"
            aria-label="Close invoke sandbox"
            onClick={onCloseDrawer}
          />
        ) : null}

        {drawerOpen && !overlayDrawer ? (
          <div
            className="ws-drawer-resizer"
            role="separator"
            aria-orientation="vertical"
            aria-label="Resize inspector"
            aria-valuemin={280}
            aria-valuemax={1100}
            aria-valuenow={drawerWidth ?? undefined}
            tabIndex={0}
            onPointerDown={startDrawerResize}
            onPointerMove={moveDrawerResize}
            onPointerUp={endDrawerResize}
            onPointerCancel={endDrawerResize}
            onDoubleClick={() => setDrawerWidth(null)}
            onKeyDown={keyDrawerResize}
          />
        ) : null}

        <aside
          id="fnscope-drawer"
          ref={drawerRef}
          aria-label="Invoke sandbox"
          className="ws-drawer"
          data-open={drawerOpen ? 'true' : 'false'}
          data-expanded={drawerExpanded ? 'true' : 'false'}
          aria-hidden={!drawerOpen}
          style={drawerWidth !== null && !overlayDrawer ? { width: drawerWidth, flexBasis: drawerWidth } : undefined}
        >
          <div className="ws-drawer-inner">{drawerActions}{drawer}</div>
        </aside>
      </div>

      {terminal}

      {statusBar}

      {provenance}
    </div>
  );
}
