# Native desktop shell (Windows, Linux, macOS)

## Why

A Tauri app that recreates menus, dialogs and file opening in HTML still feels
like a website. Native feel comes from OS-owned affordances and process
behavior:

- OS application menu with real commands and accelerators.
- OS folder/file open/save dialogs.
- Opening paths from argv, second-instance/activate, and drag-and-drop.
- Accurate window title (`<project> — fnscope`).
- Platform conventions: macOS global app menu and traffic lights; Windows/Linux
  menu bar/window behavior.

## Boundary

`apps/desktop/src-tauri` owns a `NativeShell` adapter:

- builds the platform menu with `tauri::menu` and emits existing frontend
  commands through the Tauri event bridge;
- registers single-instance/activate, argv, drag-drop and dialog hooks;
- updates window title when the active project changes;
- hides the HTML menu bar only on macOS desktop where the OS global app menu is
  always visible; Windows/Linux desktop and browser keep the HTML compact menu
  row as the visible fallback (Tauri native menu bars are not visible on the
  frameless window).

JS/UI only listens for explicit command events and never calls OS APIs directly
for menu/dialog state. Every menu item maps to an existing real command; no
placeholders. All platform-specific code is cfg-gated and compiles in CI for
Windows/Linux/macOS. The future persistent daemon may take over file-open
delivery, but the shell adapter contract stays.

## Implementation

- `apps/desktop/src-tauri/src/native_menu.rs` builds the platform menu with
  `tauri::menu` (macOS app menu + File/Edit/View/Window/Help; Windows/Linux
  File/Edit/View/Help) and emits `fnscope-menu-command` ids matching
  `ui/src/platform/nativeCommands.ts`. Native predefined items cover
  undo/redo/cut/copy/paste/select-all, minimize/maximize/fullscreen/close,
  services/hide/show-all/quit and about; no placeholder items exist.
- `apps/desktop/src-tauri/src/shell.rs` owns `pick_folder`, `pick_file`,
  `save_file_as` (native save dialog + write), `set_main_window_title`,
  `take_pending_open_path` and `deliver_open_path`; `ui_state.rs` owns persisted
  UI state. `main.rs` wires argv startup path, drag-drop, macOS `Opened`/`Reopen`
  events, the menu event handler, `app.set_menu`, and window title updates.
- `ui/src/platform/useNativeShell.ts` subscribes to menu commands, OS-opened
  paths and `take_pending_open_path`, maps commands through pure
  `nativeCommands.ts` to existing App actions/events, and calls
  `set_main_window_title`. `AppMenuBar.tsx` returns `null` only on macOS
  desktop, so browser and Windows/Linux desktop keep the visible HTML menu
  row; `TopBar.tsx` opens
  shortcut help on `fnscope:open-shortcuts`. `saveAs.ts` uses the native dialog
  in desktop. `scripts/check-desktop-acl.mjs` recognizes `pub(crate)` commands
  and verifies the updated permission allowlist.
- Single-instance activation is wired first on the builder with
  `tauri-plugin-single-instance::init`: the callback resolves a second
  instance's path argument against its cwd and emits `fnscope-open-path`, or
  focuses/raises the existing main window when no path is given. macOS
  `RunEvent::Opened`/`Reopen` cover app reopen delivery.
