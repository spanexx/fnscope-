# VERIFY — desktop IDE

**Status:** local gates green; desktop runtime verification pending the Windows installer run.

## Gates

| Gate | Command | Result |
| --- | --- | --- |
| Format | `cargo fmt --all -- --check` | clean |
| Rust | `cargo test --workspace` | green (includes the new `open_workspace` route test) |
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
  `/api/workspace/open`, asserts `scopeId: project-1`, then reads `/api/scopes` and
  `/api/scopes/project-1/fn-graph.json` and finds the real `hello` function.
- The registry refresh rebuilds `project-N` ids from `Store::list_projects`; the store revision
  cache invalidates graphs after a scan.

## Desktop runtime (to complete)

- Windows NSIS build, install over the previous app, then check: persisted JSON state across a
  real restart, `Ctrl+J` + shell command output, native picker button, Node fit, and taskbar icon.
