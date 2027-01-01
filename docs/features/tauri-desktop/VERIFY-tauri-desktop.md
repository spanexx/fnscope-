# VERIFY — Tauri desktop wrapper

**Status:** implemented on `feature/tauri-desktop`; installers build in GitHub Actions.

## Local gates

| Check | Command | Result |
| --- | --- | --- |
| Format (workspace) | `cargo fmt --all -- --check` | clean |
| Format (desktop) | `cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml -- --check` | clean |
| Workspace tests | `cargo test --workspace` | **372 passed, 0 failed** (server 104) |
| Full gate | `bash scripts/test-all.sh` | `ALL_TESTS_OK`; release build, fixture scan, server smoke and stored-open smoke green |
| Culture / workspace sim | `check-culture.sh`; `simulate.sh` | `CULTURE_OK`; `WORKSPACE_SIM_OK` |
| UI checks | `node ui/scripts/check-ui.mjs`; `npm --prefix ui test` | `UI_CHECK_OK (69 source files)`; 16 passed |
| Workflow syntax | `actionlint .github/workflows/ci.yml .github/workflows/desktop.yml .github/workflows/release.yml` | clean |
| Tauri config parse | `npx @tauri-apps/cli@2.13.0 info` | config read; OS prerequisites missing locally |
| Desktop crate check (Linux) | `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml` | blocked locally: `javascriptcoregtk-4.1` not installed |
| Desktop crate check (Windows target) | `CARGO_BUILD_JOBS=1 CARGO_PROFILE_DEV_DEBUG=0 cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml --target x86_64-pc-windows-gnu` | **green**; the full Tauri crate and `fnscope-desktop` compiled |

## Server and origin

- `workspace_server_reports_ephemeral_port_and_shuts_down` starts a real listener on
  `127.0.0.1:0`, asserts the reported port is non-zero and loopback, and shuts it down.
- `loopback_origin_on_an_ephemeral_port_is_allowed` confirms the existing guard accepts
  `http://127.0.0.1:<ephemeral>` and `http://localhost:<ephemeral>`.
- The desktop window and API share that loopback origin; no CORS or origin relaxation was
  required.

## Tauri source/API audit

- `tauri info` resolved `tauri 2.13.0`, `tauri-build 2.8.0`, `wry 0.58.2`, `tao 0.38.0`.
- A serial Windows-target check compiled the full dependency graph and `fnscope-desktop`
  successfully. The first parallel attempt hit an LLVM out-of-memory limit, not a source error;
  `CARGO_BUILD_JOBS=1` and debug-info off completed it.
- Confirmed against the downloaded Tauri 2.13 source:
  - `RunEvent::Exit`
  - `Manager::try_state`
  - `WebviewWindowBuilder::new` / `title` / `inner_size` / `min_inner_size` / `build`
  - `WebviewUrl::External`

## CI readiness

- `.github/workflows/desktop.yml` builds on tag/manual:
  - Ubuntu 24.04 with WebKitGTK 4.1 and AppIndicator/Rsvg/xdo/SSL/patchelf deps:
    deb + AppImage.
  - Windows: MSI + NSIS.
  - macOS Intel and Apple Silicon: DMG.
  - Tag builds verify `tauri.conf.json` version before bundling.
  - A publish job attaches installers to the tag release.
- `.github/workflows/ci.yml` adds `desktop-check` on Ubuntu 24.04 with the same packages and
  `cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml`.
- The existing CLI `release.yml` is unchanged.

## Workflow evidence

- Main CI run `47930070703` is green, including `desktop-check` (WebKitGTK 4.1 installed, Tauri
  crate checked) and the four CLI builds.
- Manual Desktop run `47930104702` is green:
  - Linux x64 built deb + AppImage in 5m59s;
  - Windows built MSI + NSIS in 7m54s;
  - macOS Intel and Apple Silicon built DMGs;
  - all four installer artifacts uploaded.
  The publish job was skipped because this was a manual run, not a tag; on a `v*` tag the same
  job attaches the bundles to the release.

## Limits

- This machine has neither WebKitGTK 4.1 nor a Windows Rust toolchain, so a local Linux desktop
  binary could not be produced. The Windows target cross-check compiled the crate; CI is the
  Linux/installer gate.
- Installers are unsigned; signing/notarization is deferred.
- No native folder picker, menu, tray, auto-update or deep links yet.

## Frameless header, brand and installed build (2026-12-08)

- `decorations(false)` removes the native title bar; the webview header is the drag region and
  hosts custom window controls. macOS uses an overlay title bar with a hidden title.
- The controls call `plugin:window|minimize`, `plugin:window|toggle_maximize` and
  `plugin:window|close` over the loopback origin; `capabilities/default.json` grants the window
  permissions for `remote.urls` on `http://127.0.0.1:*`.
- Live IPC probe on the installed Windows build: `window.__TAURI_INTERNALS__.invoke(
  'plugin:window|is_maximized')` returned `false`, the maximize button produced `true` at
  1920x1032, and restore returned `false` at 1280x860.
- The icon artwork is `apps/desktop/src-tauri/icon-source.png` (the supplied glossy golden
  target-eye logo on a dark rounded tile, 1024×1024); `icons/*` (32/128/256/512 PNGs, 7-size ICO,
  16–1024 ICNS) and the web favicon/header mark are generated from it, so the installer, taskbar
  and header show the same mark. `tauri.conf.json` bundles `icons/icon.png` as well. Supersedes
  the earlier `icon-source.svg` function-graph artwork (D-149).
- The first install over the old build still showed the old `{ }` in the taskbar even though the
  installed exe (`ExtractAssociatedIcon`) and the live window (`WM_GETICON`) both reported the new
  mark. Windows had cached the shell icon. Removing `%LOCALAPPDATA%\Microsoft\Windows\Explorer\
  iconcache_*.db` and restarting Explorer made the taskbar show the new icon; the app itself did
  not change. This is a Windows cache behavior, not an embedded-icon mismatch.
- Desktop run `47987939775` is green on all four jobs (Windows 3m10s, Linux 3m44s, macOS Intel
  3m9s, Apple Silicon 1m53s); the publish job is skipped because the run was manual, not a tag.
  The Windows NSIS installer was downloaded, installed silently (exit 0) and launched; the app is
  left visible.
- Signing/notarization remains deferred.

## Native window state (2026-12-08)

- Registered `tauri-plugin-window-state` 2.5.1 before setup and granted `window-state:default`.
  The plugin saves size, position and maximized state on graceful exit and restores it after the
  window is created; the terminal's own full-view state remains in `ui-state.json`.
- Windows evidence: started at `182,182 1296x869`, maximized to `-8,-8 1936x1048`, closed
  gracefully, and the next launch came back at `-8,-8 1936x1048` with `IsZoomed = true`.
- This is independent of the terminal maximize control and its persisted state.
