# PRD-TRD — detached-window-status-shortcuts

## 1. Problem

Detached Tauri windows (Assistant, Inspector, Terminal, API Workspace) inherited the app-wide
File/Edit/View native menu and had no compact bottom status bar or cross-window switcher. The
main status bar's Source Control, Live Operator, API Workspace, Workspace and theme actions had
no dedicated keyboard shortcuts or shortcut hints, and detachable windows had no direct focus
chords.

## 2. Requirements

1. **Main-only menus**
   - Native menu is attached to the main window only on Windows/Linux; panel/API windows created
     through Tauri's plugin path or `create_panel_window` show no OS menu bar.
   - macOS keeps its single global NSApp menu (documented caveat); no per-window menu removal is
     possible there.
   - Browser lanes never render `AppMenuBar` in panel or API workspace documents.
   - Main keeps the compact HTML File/Edit/View/Help row (Windows/Linux/browser) and native menu
     behavior (macOS global; main-window attachment elsewhere).
2. **Shared minimal detached status bar**
   - `DetachedWindowStatusBar` renders on every detached window: Assistant, Inspector, Terminal
     panel documents and detached API Workspace, plus the browser overlay fallback without tabs.
   - Shows compact Local-only/workspace identity, current window title, optional API
     request/verdict detail, and switcher tabs for every other open detached window (exclude
     current) with `Ctrl/Cmd+Alt+N` hints.
   - Clicking a tab focuses/raises the target via `focusPanelWindow` -> `focus_panel_window`.
   - Main `ProvenanceStrip` is unchanged for the main window and keeps its full controls.
   - Resilient at narrow widths (min-width 0, truncation, scrollable tabs, compact at <=380px).
3. **Synchronized detached window list**
   - `DETACHED_WINDOWS` catalog: `assistant`/`inspector`/`api-workbench`/`terminal` with labels
     `fnscope-panel-assistant`, `fnscope-panel-inspector`, `fnscope-panel-api-workbench`,
     `fnscope-panel-terminal`.
   - Store seeded by `listPanelWindows()` on mount/focus, local open/close updates, native
     `fnscope-panel-closed` (emitted for every panel label including API workbench), and
     workspace BroadcastChannel `{ type: 'detached-windows', open: string[] }`.
   - Opening/focusing creates/adds immediately; docking/closing removes immediately; API close
     removes its tab in all detached windows.
4. **Shortcut audit**
   - New catalog entries: Source Control `Mod+Shift+G`, Live Operator `Mod+Shift+H`
     (`Mod+Shift+O` collided with native Open File), API
     Workspace `Mod+Shift+W`, Workspace `Mod+Shift+P`, Switch Theme `Mod+Shift+T`, focus
     Assistant `Mod+Alt+1`, Inspector `Mod+Alt+2`, API Workspace `Mod+Alt+3`, Terminal
     `Mod+Alt+4` (group `Windows`).
   - Hints use `shortcutTitle`/`shortcutLabel` in every trigger/tooltip/aria/menu row and in the
     detached switcher tabs so macOS shows `⌘`/`⌥`/`⇧`.
   - Global capture-phase `GlobalShortcutHost` mounted in `ThemeProvider` (main, detached panel
     and API workspaces); suppresses typing targets (`isTypingTarget`/editable closest) and
     modal dialogs (`role="dialog" aria-modal="true"`); ignores composing/defaultPrevented.
   - Detached focus shortcuts no-op when target is closed or is the current window; never create
     windows. Focus failure refreshes the open-label list.
   - HTML View menu and native View menu expose the five status actions with matching shortcut
     chords and command ids (21 -> 26). Native command ids stay in sync with frontend
     `NATIVE_MENU_COMMAND_IDS`.

## 3. Technical design

### 3.1 State and sync

- `ui/src/state/detachedWindows.ts` (pure): descriptors/labels, normalized label list, event
  payload resolution (short id or full label), `currentDetachedWindowId()`, `switcherWindows`.
- `ui/src/state/useDetachedWindows.ts`: module store + `useSyncExternalStore` read hook
  `useDetachedWindows(currentWindow, openOverride?)`; `useDetachedWindowSync()` effect mounted
  once in `WorkspaceApp` and `ApiWorkspaceWindow`; actions `noteDetachedWindowOpened`,
  `noteDetachedWindowClosed`, `refreshDetachedWindows`, `applyDetachedWindowLabels`.
  BroadcastChannel uses existing `WORKSPACE_SYNC_CHANNEL`; `panelSync.ts` normalizes the additive
  `detached-windows` message and `useWorkspaceSync` ignores it for state snapshots.
- `App.tsx` calls `useDetachedWindowSync()`, updates `updatePanel` to note window-mode transitions,
  notes recovered panels on reconcile, and passes `statusBar={<DetachedWindowStatusBar .../>}`
  for `PANEL_WINDOW`. `AppShell.tsx` renders an optional `statusBar` slot after the terminal and
  before provenance.
- `ApiWorkspaceWindow` calls `useDetachedWindowSync`; `openApiWorkspaceWindow` notes open on
  focus/create success; `ApiWorkbench` uses `DetachedWindowStatusBar` with
  `WorkbenchStatusDetail` for last request/verdict.
- CSS: `.ws-detached-status*` + `.ws-detached-window-tab*`; panel window `.ws-body` becomes a
  flexible column child and terminal panel window `.ws-terminal` becomes static flex so the bar
  sits at the bottom without overlap.

### 3.2 Menus and native shell

- `main.rs`: `panel_closed_id(label)` strips `fnscope-panel-` for any non-empty suffix; Destroyed
  handler uses it (includes `api-workbench`); setup attaches native menu via `app.set_menu` on
  macOS and `main_window.set_menu` elsewhere; `create_panel_window` removes inherited menus on
  non-macOS; unit test covers all panel labels.
- `native_menu.rs`: View menu adds `toggle-source-control`, `toggle-live-operator`,
  `open-api-workspace`, `open-workspace`, `toggle-theme` with `CmdOrCtrl+Shift+G/H/W/P/T`;
  `MENU_COMMAND_IDS` and Rust test count updated to 26; module docs note macOS global caveat.
- `nativeCommands.ts`: mirrors the five ids, `nativeMenuAction` variants and event dispatch.
- `AppMenuBar.tsx`: guards `if (PANEL_WINDOW || API_WORKSPACE) return null`, adds the five View
  items with shortcut labels and event dispatch, and yields global chords to
  `GlobalShortcutHost` while keeping browser chrome blocking for ignored chords.

### 3.3 Shortcut wiring

- `shortcuts.ts`: key constants, extended catalog, `matchesShortcut` (modifier exactness, letter/
  digit `event.code` fallback for macOS Option chords), `globalShortcutForEvent`,
  `hasOpenModalDialog`, `isShortcutBlocked`, `shouldIgnoreGlobalShortcut`.
- `shortcutEvents.ts`: event-name constants + safe dispatcher.
- `GlobalShortcutHost.tsx`: capture keydown, guard, match, prevent/stop immediate, dispatch or
  focus. Mounted in `ThemeProvider` so every window shares it.
- `useShortcutEvents.ts` (App all windows): listens for Live Operator event and, in panel
  windows, API Workspace event (main's `ApiWorkspaceControl` owns it); theme event handled in
  `ThemeProvider`; Source Control event handled in `useSourceControlHost`; Workspace event uses
  existing `fnscope:open-annotations` listener; API window's `WorkbenchHeader` listens for Live
  Operator only when `API_WORKSPACE` (overlay handled by App).
- Visible hints updated in `SourceControlTrigger`, `ProvenanceStrip`, `ApiWorkspaceControl`,
  `ThemeSwitch`, `WorkbenchHeader`; all use `shortcutTitle`/`shortcutLabel`.
- `webviewGuards.ts` lets unblocked app chords reach `GlobalShortcutHost`, while ignored chords
  still fall through to browser chrome blocking.

## 4. Non-goals

- No backend/server route, store schema, or AI tool changes.
- No new persisted UI state fields; detached labels are runtime-only.
- No macOS per-window menu removal (platform limitation).
- No new panel types beyond Assistant, Inspector, Terminal, API Workspace.

## 5. Acceptance

- Detached windows show no File/Edit/View menu in Tauri or browser; main keeps its menu row.
- Every detached window shows the shared bottom status bar with tabs for other open windows;
  clicking focuses; open/close/add/remove syncs across windows; browser lane shows no tabs and
  does not fail.
- All nine new shortcuts exist in the catalog, work in main and detached windows, respect
  typing/modal guards, and every trigger/menu item shows accurate platform hints.
- Existing test markers and command-id parity remain intact; `App.tsx` and `AssistantPanel.tsx`
  stay within their modularity debt ceilings; new files stay <=450 lines.
