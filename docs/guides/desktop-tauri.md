# Desktop app (Tauri)

The desktop app is a native window around the same fnscope server and UI. It lives in
`apps/desktop/` and is built with Tauri 2. The browser and CLI surfaces remain available and
share the same SQLite store.

## How it works

On launch the desktop shell:

1. Opens the default fnscope store (`Store::open_default`).
2. Builds the stored-project workspace with `stored_workspace_config`.
3. Starts the Axum server on an ephemeral loopback address, `127.0.0.1:0`.
4. Creates a window pointed at the actual port.
5. Sends the server a graceful-shutdown signal when the last window closes.

Because the port is ephemeral, the app never fights the browser CLI for `4310`. The window and
the server are one process; closing the window ends the server.

The desktop app is its own Cargo workspace (`apps/desktop/src-tauri` is excluded from the root
workspace) so the browser/CLI workspace does not need WebKitGTK just to run `cargo test`.

The contract and evidence are in `docs/features/tauri-desktop/` and
`docs/features/desktop-ide/`.

## Prerequisites

- **Rust 1.90 or newer.**
- **Linux:** WebKitGTK 4.1 plus the usual Tauri packages:

  ```bash
  sudo apt-get install -y libwebkit2gtk-4.1-dev libayatana-appindicator3-dev \
    librsvg2-dev libxdo-dev libssl-dev patchelf
  ```

- **Windows:** WebView2 and the Visual Studio build tools.
- **macOS:** Xcode command-line tools.

The JavaScript side has no application dependencies beyond the Tauri CLI, which is installed by
`npm install`.

## Develop

```bash
npm install --prefix apps/desktop
npm --prefix apps/desktop run tauri -- dev
```

The dev command opens the native window against a locally built debug binary.

## Build

```bash
npm --prefix apps/desktop run tauri -- build
```

Bundles land under `apps/desktop/src-tauri/target/release/bundle/`. The `Desktop` GitHub
Actions workflow builds MSI/NSIS, DMG and deb/AppImage installers on a tag or manual dispatch.
Installers are currently **unsigned**, so Windows SmartScreen and macOS quarantine may warn.

Builds are per platform; there is no cross-platform desktop bundle.

## What the desktop shell owns

The Rust shell adds a small set of native commands on top of the shared server:

| Command | Purpose |
| --- | --- |
| `load_ui_state` / `save_ui_state` | Persist the workspace UI state as JSON under the app data directory (`ui-state.json`). |
| `terminal_run` | Run one terminal command off the UI thread and return its result. |
| `terminal_start`, `terminal_poll`, `terminal_cancel` | Stream a command's output and allow cancellation. |
| `terminal_complete` | List directory entries for context-aware prompt completion. |
| `pick_folder` | Native folder picker for opening a project. |

The app also uses the Tauri window-state plugin to restore window size and position.

The UI chooses the native path through `ui/src/lib/desktop.ts`; the browser build degrades to
the normal HTTP endpoints and hides native-only controls.

## Integrated terminal

The terminal dock works in the browser and the desktop app, but with different execution
paths:

- **Browser:** the server owns PTY sessions under `/api/terminal/sessions...`. Routes are
  loopback-only unless `FNSCOPE_ALLOW_REMOTE_TERMINAL=1`; at most 32 sessions are allowed per
  server. The shell comes from `FNSCOPE_TERMINAL_SHELL`, otherwise `powershell.exe` on Windows,
  otherwise `$SHELL`, otherwise `/bin/sh`.
- **Desktop:** the shell can additionally use the Tauri commands above, which keeps command
  execution inside the desktop process.

The dock has two kinds of tabs: Cards (structured renders of command output) and PTY tabs
(xterm.js attached to a server session). See [interface and views](interface-and-views.md) for
the dock controls.

## Panels and native windows

The assistant, terminal and inspector can be docked, floated over the canvas, or — in the
desktop app only — popped out into a native window. Floating bounds persist per panel. The
browser build hides the pop-out control because it cannot create native windows.

Panel state synchronizes across windows through the `fnscope-workspace-sync` channel, so a
popped-out assistant and the main window stay on the same runtime.

## Invocation mode

The desktop shell currently starts the workspace with `InvokeMode::Simulate`. The invoke drawer
therefore labels desktop runs as simulated. The browser server supports `--invoke node`,
`python`, `go` and `rust`; launch the browser surface when you need a live runner.

This is a current limitation, not a UI bug. The desktop wrapper intentionally does not expose
runner selection yet.

## Updating all surfaces

A desktop build embeds its own copy of `ui/dist` and the server. Refreshing a browser tab does
not update the app, and rebuilding the CLI does not update either. The delivery rule is:

1. Build the UI: `bash ui/build.sh`.
2. Rebuild and reinstall the desktop bundle.
3. Reinstall the WSL CLI and refresh the Windows CLI.
4. Verify the change **inside the Tauri window**.
5. Run `bash scripts/check-surfaces.sh` and confirm `SURFACES_OK`.

The full procedure and the meaning of a stale build stamp are in
[surface checklist](../workflows/surface-checklist.md).

## Troubleshooting

- **The window opens but the UI is blank.** Check that the embedded UI was built
  (`ui/dist/index.html`) before the desktop binary was compiled.
- **Linux fails to build with a WebKit error.** Install the WebKitGTK 4.1 development
  packages above; the older 4.0 packages are not a drop-in replacement.
- **The app shows an older UI than the browser.** The app is a separate install. Rebuild and
  reinstall it; see the surface checklist.
- **Port conflicts.** The desktop app uses an ephemeral port and should not conflict with a
  browser server. A conflict usually means another process is holding the app's server; close
  and reopen the app.
- **Live invocation is unavailable.** Expected: the desktop shell starts in simulate mode.
  Use the browser surface for live runners.

## Related docs

- `apps/desktop/README.md` — the short developer README.
- `docs/features/tauri-desktop/PRD-TRD-tauri-desktop.md` — architecture and decisions.
- `docs/features/desktop-ide/PRD-TRD-desktop-ide.md` — desktop-specific UI work.
- [surface checklist](../workflows/surface-checklist.md) — the four-surface delivery gate.
- [RELEASING](../RELEASING.md) — packaging and release notes requirements.
