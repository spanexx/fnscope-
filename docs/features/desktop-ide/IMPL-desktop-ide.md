# IMPL — desktop IDE

## Shape

| Area | Files |
| --- | --- |
| Persisted state | `ui/src/state/uiState.ts`, `ui/src/App.tsx`, `ui/src/components/ThemeProvider.tsx`, desktop `main.rs` |
| Explorer | `ui/src/components/TopBar.tsx`, `ui/src/components/AppShell.tsx`, `ui/src/input.css` |
| Terminal | `ui/src/terminal/Terminal.tsx`, `ui/src/lib/terminal.ts`, desktop `terminal.rs`, `main.rs` |
| Open/scan | `ui/src/api.ts`, `ui/src/components/TopBar.tsx`, server `lib.rs`/`workspace.rs` |
| Window state | desktop `Cargo.toml`, `main.rs`, `capabilities/default.json` |
| Node fit | `ui/src/lib/nodeView.ts`, `ui/src/views/NodeView.tsx`, `views/props.ts` |

## Decisions

- **Tauri JSON file, not browser storage, for the desktop.** The server binds `127.0.0.1:0`, so
  every launch has a different origin and localStorage is empty. The shell reads/writes one JSON
  object under the app data directory; the browser keeps the same object in localStorage.
- **Registry hot refresh.** `ScopeRegistry` owns `RwLock<Vec<ScopeConfig>>` and
  `RwLock<String>`. `refresh_from_store()` rebuilds scopes from `Store::list_projects()` using a
  stable hash of each canonical root, so a persisted id points at the same project even though the
  store orders by `updated_at`; a terminal scan or folder open becomes visible without restarting
  the server (and therefore without losing the webview session).
- **Scanning stays in the server.** `POST /api/workspace/open` calls `fnscope_core::scan` and
  `Store::upsert_graph` on a blocking task, then refreshes the registry. This reuses the exact
  scanner the CLI uses and keeps the desktop crate free of scanner logic.
- **Bounded command runner.** `terminal_run` captures combined stdout/stderr with a 120 s deadline
  and kills the process tree on timeout. Each command is independent; only `cd` is interpreted to
  keep a session directory. This satisfies the locked "command runner" option without a PTY.
- **Native window state.** `tauri-plugin-window-state` is registered before setup; it saves size,
  position and maximized state on exit and restores it after window creation. The terminal's
  `terminalMaximized` UI state is separate.
- **Fit, then keep the user's view.** Auto-fit keys off anchor + direction + the first measured
  size. Wheel/drag/zoom set `userAdjusted`; a later container resize does not reset their view.
- **Fit may zoom in.** `fitCanvas` uses a 1.6 cap so one or two cards fill a sensible share of the
  canvas, and a 0.1 floor so a wide graph is fully visible. Manual zoom still clamps 0.35–2.5.

## Wiring

- `main.rs`: `.plugin(tauri_plugin_dialog::init())`, `.invoke_handler(generate_handler![load_ui_state,
  save_ui_state, terminal_run, pick_folder])`; reads the saved theme before building the window URL.
- Because the webview origin is loopback-remote, Tauri's ACL covers app commands. `build.rs`
  declares those four commands with `AppManifest::commands`, `permissions/app.toml` adds the
  `allow-desktop-commands` permission, and `capabilities/default.json` grants it alongside the
  existing `remote.urls` scope.
- `terminal_run` accepts `cwd` from the UI (the active scope root) and returns the new cwd.
- `App` owns the persisted values through `useSyncExternalStore`; `setUiState` writes localStorage
  immediately and debounces the Tauri save.
- `AppShell` hosts the sidebar splitter and the floating terminal dock; the dock is fixed above the
  footer and never reflows the canvas (see `docs/features/terminal-output/`).
- `CanvasViewProps` gains `nodeDirection` + `onNodeDirectionChange`; `NodeView` no longer owns it.
- `Terminal` calls `onWorkspaceChanged` after `invalidate`, which posts the refresh endpoint and
  reloads the workspace.

## Tests

- `ui/scripts/test-lib.mjs`: UI-state normalization/clamping, terminal tokenizing/scan detection/
  cd parsing, and Node fit for 1 node, a 2-node chain, a wide graph and the 100–160% cap.
- Rust: `workspace` refresh adds store projects; `open` route scans a temp TS project and returns
  its new scope; terminal `cd`/scan detection unit tests in the desktop crate are covered by CI
  because the desktop crate cannot compile locally without WebKitGTK.

## Known limits

- No PTY, no streaming output while a long command runs; output appears on completion.
- Browser lane cannot run commands or use the native picker.
- First-run empty store still needs `fnscope scan` (startup config requirement is unchanged).
