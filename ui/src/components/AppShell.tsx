import React, { useEffect, useRef } from 'react';
import { setInert } from '../lib/focus';
import { useMediaQuery } from '../state/useMediaQuery';
import { useFocusTrap } from '../state/useFocusTrap';

interface AppShellProps {
  topBar: React.ReactNode;
  sidebar: React.ReactNode;
  canvas: React.ReactNode;
  assistant: React.ReactNode;
  drawer: React.ReactNode;
  provenance: React.ReactNode;
  terminal: React.ReactNode;
  sidebarOpen: boolean;
  sidebarWidth: number;
  onSidebarWidthChange: (width: number) => void;
  assistantOpen: boolean;
  drawerOpen: boolean;
  drawerExpanded: boolean;
  onCloseSidebar: () => void;
  onCloseDrawer: () => void;
}

/**
 * Layout and focus boundaries only: resizable sidebar, canvas, assistant dock,
 * drawer, terminal and provenance footer. Below 1180px the drawer is modal;
 * below 980px the sidebar is modal. Closed panels stay mounted but inert.
 */
export default function AppShell({
  topBar,
  sidebar,
  canvas,
  assistant,
  drawer,
  provenance,
  terminal,
  sidebarOpen,
  sidebarWidth,
  onSidebarWidthChange,
  assistantOpen,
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

        <aside
          id="fnscope-assistant-dock"
          aria-label="Assistant"
          className="ws-assistant-dock"
          data-open={assistantOpen ? 'true' : 'false'}
          aria-hidden={!assistantOpen}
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

        <aside
          id="fnscope-drawer"
          ref={drawerRef}
          aria-label="Invoke sandbox"
          className="ws-drawer"
          data-open={drawerOpen ? 'true' : 'false'}
          data-expanded={drawerExpanded ? 'true' : 'false'}
          aria-hidden={!drawerOpen}
        >
          <div className="ws-drawer-inner">{drawer}</div>
        </aside>
      </div>

      {terminal}

      {provenance}
    </div>
  );
}
