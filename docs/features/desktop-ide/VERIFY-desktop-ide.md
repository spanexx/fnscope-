# VERIFY — desktop IDE

**Status:** verified on Windows (2026-12-08); installers unsigned.

## Gates

| Gate | Command | Result |
| --- | --- | --- |
| Format | `cargo fmt --all -- --check` | clean |
| Rust | `cargo test --workspace` | **373 passed, 0 failed**, including the new `open_workspace` route test |
| UI build | `bash ui/build.sh` | `dist/app.js` ~503 kB, `dist/app.css` ~40 kB |
| UI source/dist | `node ui/scripts/check-ui.mjs` | `UI_CHECK_OK (76 source files)` |
| UI tests | `node --test ui/scripts/test-lib.mjs` | **18 passed** (state, terminal, fit, existing helpers) |
| Culture | `bash scripts/check-culture.sh` | `CULTURE_OK` |

## Browser evidence (Python fixture, `:4321`)

- Explorer: click closed it; hover over the logo for 700 ms left it closed; click reopened it.
- Splitter: drag from 270 px to 360 px; state stored `sidebarWidth: 360`; no canvas errors.
- Terminal: `Ctrl+J` opened it at 240 px, `echo hello` produced the desktop-only notice in the
  browser lane, `Ctrl+J` closed it; `terminalOpen` persisted.
- Node view: one block auto-fit to **160%**, centered (canvas 871×695, `matrix(1.6, …, 226.5,
  253.7)`); direction Callers re-fit to 149%; wheel zoom changed it to 214%; Fit restored 149%.
- Persistence after reload: graphite theme, Node view, Callers direction, 360 px explorer,
  selected function `add`, terminal closed all restored. No console errors.
- Open folder button is absent in the browser lane, as intended; the native picker is desktop-only.

## Rust route evidence

- `tests::open_workspace_scans_a_folder_and_registers_it` creates a temp TS project, POSTs
  `/api/workspace/open`, asserts a stable `project-<hash>` scope id, then reads `/api/scopes` and
  the returned scope's graph and finds the real `hello` function.
- Scope ids hash the canonical project root, so a re-scan (which reorders `list_projects` by
  `updated_at`) cannot move a persisted selection to another project.
- The registry refresh rebuilds the scope list from `Store::list_projects`; the store revision
  cache invalidates graphs after a scan.

## Desktop runtime evidence

- Windows NSIS `fnscope 0.11.1` from Desktop run `47999270479` (all four jobs green) installed
  over the previous build; the app launched and stayed responsive.
- Durable state landed at `%APPDATA%\dev.fnscope.desktop\ui-state.json` with
  `scopeId`, `selectedFnId`, `view`, `nodeDirection`, `sidebarOpen`, `sidebarWidth`,
  `terminalOpen`, `terminalHeight` and `theme`.
- Terminal: `Ctrl+J` opened the panel at 240 px; `echo hello` returned `hello`; the same shortcut
  closes it. The browser lane still shows the desktop-only notice.
- Restart: the relaunched window loaded `?theme=graphite` and restored graphite, Node view,
  Callers, a 340 px explorer, a 240 px terminal and selected function `absolute` without a flash.
- Native picker: clicking **Open folder** opened the `Open a folder in fnscope` dialog; it was
  closed with `WM_CLOSE` and the app stayed responsive.
- Auto-scan: `POST /api/workspace/open` on `tests/fixtures/python_app` returned a stable
  `project-a927…` id and `/api/scopes` showed `python_app` with 6 functions; `DELETE` removed it.
- The first build surfaced `Command terminal_run not allowed by ACL` because the loopback webview
  is a remote origin. `build.rs` now declares the four app commands, `permissions/app.toml`
  grants `allow-desktop-commands`, and the capability references it; the rebuilt installer is the
  verified one above.
- Node view restored at 151% for the 3-card Callers graph; the fitted one-node case was verified
  at 160% in the browser.
- Signing/notarization remains deferred.
