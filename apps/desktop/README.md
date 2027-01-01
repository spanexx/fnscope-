# fnscope desktop

Tauri 2 wrapper around the existing fnscope server and UI.

## Native shell

- OS application menu built in Rust (`src/native_menu.rs`): macOS app menu +
  File/Edit/View/Window/Help; Windows/Linux File/Edit/View/Help. Items emit
  `fnscope-menu-command` ids handled by `ui/src/platform/nativeCommands.ts`.
- Native folder/file pickers, Save As dialog, window title
  (`<project> — fnscope`), argv open path and drag-drop go through
  `src/shell.rs`; the browser keeps the HTML menu fallback.

## How it works

The app opens the same SQLite store as `fnscope open`, builds the stored-project workspace,
starts the Axum server on `127.0.0.1:0`, and creates a window at the actual loopback URL. Closing
the last window sends the server a graceful-shutdown signal.

The browser/CLI lane is unchanged: `fnscope` still serves the UI in your default browser.

## Prerequisites

- Rust 1.90+.
- Linux: WebKitGTK 4.1 (`libwebkit2gtk-4.1-dev`), AppIndicator, Rsvg, xdo, OpenSSL and
  `patchelf`.
- Windows: WebView2 and the Visual Studio build tools.
- macOS: Xcode command-line tools.

## Development

```bash
npm install --prefix apps/desktop
npm --prefix apps/desktop run tauri -- dev
```

## Build

```bash
npm --prefix apps/desktop run tauri -- build
```

Bundles land under `src-tauri/target/release/bundle/`. The `Desktop` workflow builds MSI/NSIS,
DMG and deb/AppImage on tags and manual dispatch.

The app currently uses simulate mode for invocations. The browser lane still supports every
live runner mode.

## Icons

`src-tauri/icon-source.png` (the glossy golden target-eye logo on a dark rounded tile, 1024×1024)
is the single source for the generated `icons/` set and the web header/favicon:

```bash
npx @tauri-apps/cli@2.13.0 icon src-tauri/icon-source.png
```

The committed `icons/` include `32x32.png`, `128x128.png`, `128x128@2x.png`, the 512px
`icon.png`, a multi-size `icon.ico` and `icon.icns`; keep them in step when the master changes.
