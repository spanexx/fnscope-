# PRD-TRD — Tauri desktop wrapper

**Status:** implemented on `feature/tauri-desktop`; additive to `0.11.1`.

## Goal

Ship a local desktop window for fnscope using Tauri 2 while keeping the browser/CLI lane and the
existing UI/API unchanged.

## Architecture

```text
Tauri window (native)
      │  http://127.0.0.1:<ephemeral>
      ▼
existing Axum workspace server ── existing store + runners
      ▲
      └── ui/dist (served by the same router)
```

- The desktop binds `127.0.0.1:0`, reads the actual listener address, and opens
  `WebviewUrl::External(url)`.
- The server runs on a Tokio runtime owned by `DesktopState`; `RunEvent::Exit` sends the
  graceful-shutdown signal and waits for the axum task.
- The Tauri window is created in `setup`, so the URL is known before it loads.

## Shared changes

- `fnscope_server::WorkspaceServer` owns `addr`, a oneshot shutdown sender and the axum task.
- `serve_workspace_with` uses the actual bound address for `on_ready` and its log line.
- `stored_workspace_config` / `project_names` live in `fnscope-server`; the CLI delegates.
- Root `Cargo.toml` excludes `apps/desktop/src-tauri`; the desktop crate has its own workspace.

## Desktop crate

`apps/desktop/src-tauri`

- `Cargo.toml` — Tauri 2, `tauri-build`, `fnscope-server`, `fnscope-store`, Tokio, `url`.
- `tauri.conf.json` — product `fnscope`, identifier `dev.fnscope.desktop`, bundle targets `all`,
  icon set, `frontendDist` pointing at `ui/dist` (the window itself is external).
- `src/main.rs` — store/config/server start, dynamic window, shutdown on exit.
- `capabilities/default.json` — `core:default` for the `main` window.
- `icons/` — generated from a simple `{ }` source icon.

## CI

- `.github/workflows/desktop.yml` builds installers on tags and manual dispatch:
  - Ubuntu 24.04: WebKitGTK 4.1 deps, deb + AppImage.
  - Windows: MSI + NSIS.
  - macOS Intel and Apple Silicon: DMG.
  - A publish job attaches all bundles to the tag release.
- `.github/workflows/ci.yml` adds `desktop-check` on Ubuntu 24.04 with the same WebKitGTK deps.
- The existing CLI `release.yml` is untouched.

## Verification

- `cargo fmt --all -- --check`
- `cargo test --workspace`
- `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml` where WebKitGTK 4.1 is present
- `node ui/scripts/check-ui.mjs`, `npm --prefix ui test`
- Workflow YAML parse check and a local server/origin test.

## Limits

- The local machine does not have WebKitGTK 4.1 or a Windows Rust toolchain, so the desktop
  crate cannot be compiled here. CI installs the required libraries and is the compile gate.
- No native folder picker, menu, tray, auto-update or signing yet.
- The Tauri window loads an HTTP loopback URL; the existing origin guard allows loopback
  hosts, and a unit test covers an ephemeral-port origin.
