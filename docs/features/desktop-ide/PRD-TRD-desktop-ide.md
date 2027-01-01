# PRD-TRD — desktop IDE

**Status:** Locked (requirements in `GRILL-desktop-ide.txt`).

## Goal

Make the desktop shell feel like a persistent IDE: restore the workspace exactly, turn the
explorer into a click-only resizable panel, add a real command terminal, open/scan folders from
the UI, and make Node view fit the viewport.

## 1. Persistent UI state

- One JSON object, persisted by the Tauri shell at `<app data>/ui-state.json`; the browser lane
  keeps the same shape in `localStorage` (`fnscope-ui-state`).
- Fields: `scopeId`, `selectedFnId`, `view`, `nodeDirection`, `sidebarOpen`, `sidebarWidth`,
  `terminalOpen`, `terminalHeight`, `terminalMaximized`, `terminalHistory`, `theme`.
- Hydration is asynchronous on desktop (one `invoke('load_ui_state')`), synchronous from
  localStorage in the browser. The first boot waits for hydration so it does not flash a
  different scope.
- Theme is also mirrored to the existing `fnscope-workspace-theme` key and passed in the window
  URL (`?theme=`) so the pre-paint script applies the right palette.
- Validation clamps widths/heights and rejects unknown view/direction/theme values.

## 2. Explorer

- Hovering the logo only swaps the mark for the panel icon; it never opens the sidebar.
- Clicking toggles the sidebar. Narrow windows keep the modal drawer behavior.
- A vertical splitter between the sidebar and canvas resizes within `220..480` px; arrow keys
  resize by 16 px; the width persists.
- The splitter is hidden while the sidebar is closed or in overlay mode.

## 2b. Native window state

- Tauri’s window-state plugin saves window size, position and maximized state on exit and restores
  them at the next launch. The desktop window is created with the normal 1280×860 default only when
  no saved state exists.
- This is independent of the terminal’s `terminalMaximized` UI state.

## 3. Terminal

- Floating dock, toggled by `Ctrl+J` and a header button; it overlays the canvas without changing
  its height, and the height is resizable within `120..480` px and persisted. See
  `docs/features/terminal-output/` for the input-at-top layout and formatted output model.
- Rust command `terminal_run(command, cwd)` runs one command through `powershell -NoProfile
  -Command` on Windows or `bash -lc` elsewhere with a bounded timeout, returning
  `{ output, cwd, code, invalidate }`.
- A simple `cd <path>` is handled in-process (relative to the session cwd) because a per-command
  shell cannot persist its directory.
- `invalidate` is true for a successful `fnscope scan|open` command. The UI then posts
  `POST /api/workspace/refresh` and reloads the scope list.
- Browser lane: the terminal panel explains that commands need the desktop shell.

## 4. Open folder / scan

- Tauri command `pick_folder` uses the native dialog plugin.
- `POST /api/workspace/open { path }` canonicalizes the directory (a file maps to its parent),
  scans it with `fnscope-core` into the configured store, refreshes the registered scopes, and
  returns the new scope id.
- `POST /api/workspace/refresh` rebuilds the scope registry from the store (used by the terminal).
- The UI stores the returned scope id and reloads; the new scope becomes active.

## 5. Node view

- `fitCanvas` uses the visible world bounds, padding 32, a readable cap of 160%, and a fit floor
  of 10%; `zoomAtPoint`/manual controls keep the existing 35–250% range.
- Auto-fit runs when the anchor or direction changes and on the first measured viewport, not on
  every resize after the user has panned/zoomed.
- The Fit button always re-centers and re-fits. The percentage reports the real scale.

## Out of scope

- Full PTY/ANSI emulation, command streaming while running.
- First-run empty-store layout; the desktop still requires one stored project to start.
- Persisting the invoke drawer, assistant panel, search text or call-path trail.

## Detached window chrome and global shortcuts addendum (2027-01-01)

- Detached native windows (Assistant, Inspector, Terminal, API Workspace) show no File/Edit/View
  menu bar on Windows/Linux; the main window owns the native menu there, while macOS keeps its
  shared global NSApp menu. Main keeps the compact HTML menu row.
- Every detached window has a shared minimal bottom `DetachedWindowStatusBar` with workspace
  identity and focus tabs for all other open detached windows; window labels sync through native
  list/close events and the workspace BroadcastChannel. Browser lanes gracefully show no tabs.
- Global shortcuts include Source Control `Mod+Shift+G`, Live Operator `Mod+Shift+H`, API
  Workspace `Mod+Shift+W`, Workspace `Mod+Shift+P`, Switch Theme `Mod+Shift+T`, and detached
  focus `Mod+Alt+1..4`; hints use `shortcutTitle`/`shortcutLabel`, and typing/modal guards apply.
