# IMPL — Tauri desktop wrapper

## Shared server

`crates/fnscope-server/src/workspace.rs`

- Added `project_names` and `stored_workspace_config`; the CLI delegates to them.
- Added `WorkspaceServer`:
  - `start(config)` binds the configured address (`127.0.0.1:0` works), reads
    `listener.local_addr()`, rewrites `config.bind` to the actual address, and spawns
    `axum::serve(...).with_graceful_shutdown(...)`.
  - `addr()` returns the OS-assigned port.
  - `wait()` is the CLI/browser lane.
  - `shutdown()` sends the oneshot and joins the task.
- `serve_workspace_with` reports the actual address, not the requested `:0`.

`crates/fnscope-cli/src/launch.rs`

- `project_names` and `stored_workspace_config` are thin wrappers over the shared functions;
  the CLI tests keep their previous call sites.

## Desktop crate

`apps/desktop/src-tauri/Cargo.toml`

- Standalone Cargo workspace so the root `cargo test --workspace` never needs WebKitGTK.
- Depends on `tauri = "2"`, `tauri-build = "2"`, `fnscope-server`, `fnscope-store`, Tokio and
  `url`.

`apps/desktop/src-tauri/src/main.rs`

- Opens `Store::open_default()`.
- Builds the stored-project workspace with `stored_workspace_config(...)`, binding
  `127.0.0.1:0`.
- Starts `WorkspaceServer` on a multi-thread Tokio runtime.
- Builds `WebviewWindowBuilder` with `WebviewUrl::External("http://<actual>")`, title `fnscope`,
  1280×860 default and 900×600 minimum.
- Owns `DesktopState { runtime, server }`; `RunEvent::Exit` sends graceful shutdown.
- Windows subsystem flag in release builds.

`apps/desktop/src-tauri/tauri.conf.json`

- `productName: fnscope`, `identifier: dev.fnscope.desktop`, `version` synced by the release
  script, `frontendDist: ../../../ui/dist`, bundle `all`, icon set under `icons/`.

`apps/desktop/src-tauri/capabilities/default.json`

- `core:default` for the `main` window; no native plugin permissions yet.

`apps/desktop/package.json` + lock

- `@tauri-apps/cli` `^2.13.0`, script `tauri`.

## Icons

- `icon-source.png` is the unified master: the supplied glossy golden target-eye artwork
  composited on a dark rounded tile (1024×1024), generated 2027-01-01 (D-149).
- Desktop PNG/ICO/ICNS are generated from that master: `32x32.png`, `128x128.png`,
  `128x128@2x.png` (256), `icon.png` (512, listed in `tauri.conf.json`), `icon.ico`
  (16/24/32/48/64/128/256) and `icon.icns` (16–1024). The UI header/favicon use the same art
  via 128px/64px PNG data URLs. `npx @tauri-apps/cli icon` can regenerate the Tauri set from
  `src-tauri/icon-source.png`.

## Workflows

`.github/workflows/desktop.yml`

- Tag/manual matrix: Ubuntu 24.04, Windows, macOS Intel, macOS ARM.
- Linux installs `libwebkit2gtk-4.1-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`,
  `libxdo-dev`, `libssl-dev`, `patchelf`, `file`, `curl`, `wget`.
- Builds with `--bundles deb,appimage`, `msi,nsis`, or `dmg`.
- Uploads bundles; a publish job attaches them to the tag release.
- Verifies the tag against `tauri.conf.json` before bundling.

`.github/workflows/ci.yml`

- Adds `desktop-check` on Ubuntu 24.04 with the same dependencies, running
  `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml`.

## Release script

`scripts/release.sh`

- Bumps root `Cargo.toml`/lock plus the desktop `Cargo.toml`/lock, `tauri.conf.json`,
  `package.json` and `package-lock.json` so CLI and desktop tags stay in step.

## Security / origin

- The desktop window and API are the same loopback origin, so the existing Host/Origin guard
  accepts the requests. A unit test covers `http://127.0.0.1:<ephemeral>` and
  `http://localhost:<ephemeral>`.
- The server still rejects foreign origins and cross-site fetches.
