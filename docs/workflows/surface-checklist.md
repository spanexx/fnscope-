# Surface checklist — browser, CLI and Tauri desktop

fnscope ships on three surfaces from one source tree, and each one is installed
separately:

| Surface | What it runs | Where it lives | How it is refreshed |
| --- | --- | --- | --- |
| Browser workspace | `fnscope open` serving the embedded `ui/dist` | the server port printed by the CLI | `bash ui/build.sh`, then restart the server |
| WSL CLI | `crates/fnscope-cli` | the `fnscope` first on `PATH` (usually `~/.local/bin`) | `cargo install --path crates/fnscope-cli --locked --force --root ~/.local` |
| Tauri desktop | `apps/desktop` with the same embedded UI and in-process server | the per-user install (`%LOCALAPPDATA%\fnscope\fnscope-desktop.exe` on Windows) | `Desktop` workflow artifact, then install the bundle and reopen the app |

The Tauri app is the surface the person actually runs. A green browser tab is
**not** evidence that the app was updated: the app carries its own copy of the UI
and the server inside the executable, so it only changes when a new bundle is
built and installed.

## The rule

Any change under `ui/`, `crates/` or `apps/desktop/` must be delivered to all
three surfaces before the job is called done. Rebuilding the browser server and
reinstalling the CLI is not enough.

## Procedure

1. Build the UI once: `bash ui/build.sh` (commits `ui/dist`).
2. Restart the browser server and check the changed behavior there.
3. Reinstall the CLI: `cargo install --path crates/fnscope-cli --locked --force --root ~/.local`.
4. Rebuild and reinstall the desktop app:
   - `gh workflow run Desktop --ref main -f publish=false`
   - `gh run download <run-id> -n desktop-windows-x64` (or the matching platform artifact)
   - close the running `fnscope-desktop.exe`
   - install the new NSIS/MSI bundle over the existing per-user install
   - reopen the app
5. Verify the change **inside the Tauri window**, not only in the browser tab.
6. Run the gate below, then `bash scripts/check-culture.sh`.

## The gate

`bash scripts/check-surfaces.sh` compares a content fingerprint of `ui/src` and
`ui/index.html` with the build stamp embedded in each surface:

- `ui/dist/index.html` for the browser bundle,
- the installed `fnscope` binary for the CLI,
- the installed `fnscope-desktop.exe` for the Tauri app.

`ui/build.sh` writes the stamp into the served copy of `index.html`; the server
embeds that file, so the same stamp ends up in both executables. The check is
content-based on purpose: timestamps lie across checkouts, worktrees, CI rebuilds
and copied `dist` directories.

A stale surface prints `[FAIL]` with the stamp it carries and the stamp this tree
expects, then exits non-zero with `SURFACES_STALE`. A current tree prints
`SURFACES_OK`. The gate is local-only (it reads the machine's installed app), so
it is not wired into CI.

## Limits

- The stamp covers the UI bundle. A server-only change does not move the stamp,
  so the desktop app still has to be rebuilt for it; the procedure above is
  mandatory regardless of what the stamp says.
- A binary built before the stamp existed reports `carries no build stamp`.
  Rebuild it once and the gate works from then on.
- `FNSCOPE_DESKTOP_BIN` overrides the auto-detected desktop binary path, which is
  useful on machines where the app is installed elsewhere.
