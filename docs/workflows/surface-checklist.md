# Surface checklist — browser, CLIs and Tauri desktop

fnscope ships on four installs from one source tree, and each one is installed
separately:

| Surface | What it runs | Where it lives | How it is refreshed |
| --- | --- | --- | --- |
| Browser workspace | a `fnscope` server serving the embedded `ui/dist` | the server port printed by the CLI | `bash ui/build.sh`, then restart the server with a matching build |
| WSL CLI | `crates/fnscope-cli` | the `fnscope` first on `PATH` (usually `~/.local/bin`) | `cargo install --path crates/fnscope-cli --locked --force --root ~/.local` |
| Windows CLI | the same crate, rebuilt for Windows | `%USERPROFILE%\.local\bin\fnscope.exe` | download the Desktop workflow's `cli-windows-x64` artifact, then `bash scripts/install-windows-cli.sh <fnscope.exe>` |
| Tauri desktop | `apps/desktop` with the same embedded UI and in-process server | the per-user install (`%LOCALAPPDATA%\fnscope\fnscope-desktop.exe` on Windows) | `Desktop` workflow artifact, then install the bundle and reopen the app |

The Tauri app is the surface the person actually runs. A green browser tab is
**not** evidence that the app was updated: the app carries its own copy of the UI
and the server inside the executable, so it only changes when a new bundle is
built and installed. The Windows `fnscope.exe` is a second CLI install: it can be
older than the WSL one while sharing the same database, which is exactly how a
browser tab ends up without a button the app already has.

## The rule

Any change under `ui/`, `crates/` or `apps/desktop/` must be delivered to all
installs before the job is called done. Rebuilding the browser server and
reinstalling one CLI is not enough.

## Procedure

1. Build the UI once: `bash ui/build.sh` (commits `ui/dist`).
2. Restart the browser server and check the changed behavior there.
3. Reinstall the WSL CLI: `cargo install --path crates/fnscope-cli --locked --force --root ~/.local`.
4. Rebuild and reinstall the desktop app:
   - `gh workflow run Desktop --ref main -f publish=false`
   - `gh run download <run-id> -n desktop-windows-x64` (or the matching platform artifact)
   - close the running `fnscope-desktop.exe`
   - install the new NSIS/MSI bundle over the existing per-user install
   - reopen the app
5. Refresh the Windows CLI from the same workflow run:
   - `gh run download <run-id> -n cli-windows-x64`
   - `bash scripts/install-windows-cli.sh <downloaded>/fnscope.exe`
6. Verify the change **inside the Tauri window**, not only in the browser tab.
7. Run the gate below, then `bash scripts/check-culture.sh`.

## The gate

`bash scripts/check-surfaces.sh` compares a content fingerprint of `ui/src` and
`ui/index.html` with the build stamp embedded in each surface:

- `ui/dist/index.html` for the browser bundle,
- the WSL `fnscope` binary,
- the Windows `%USERPROFILE%\.local\bin\fnscope.exe`,
- the installed `fnscope-desktop.exe` for the Tauri app.

`ui/build.sh` writes the stamp into the served copy of `index.html`; the server
embeds that file, so the same stamp ends up in every executable. The check is
content-based on purpose: timestamps lie across checkouts, worktrees, CI rebuilds
and copied `dist` directories.

A stale surface prints `[FAIL]` with the stamp it carries and the stamp this tree
expects, then exits non-zero with `SURFACES_STALE`. A current tree prints
`SURFACES_OK`. The gate is local-only (it reads the machine's installed apps), so
it is not wired into CI.

## Server freshness

`/api/health` now returns `ok`, `tool`, `version` and `ui_hash` (read from the
embedded `index.html` stamp). The CLI's `active_server::resolve` only reuses a
server whose `version` and `ui_hash` match its own; an older server's
`server.json` is removed instead of being trusted. Embedded assets are sent with
`Cache-Control: no-store, no-cache, must-revalidate` and `Pragma: no-cache`, so a
long-lived tab cannot keep a pre-build bundle.

## Limits

- The stamp covers the UI bundle. A server-only change does not move the stamp,
  so the desktop app and both CLIs still have to be rebuilt for it; the procedure
  above is mandatory regardless of what the stamp says.
- A binary built before the stamp existed reports `carries no build stamp`.
  Rebuild it once and the gate works from then on.
- `FNSCOPE_DESKTOP_BIN` and `FNSCOPE_WINDOWS_CLI` override the auto-detected
  binary paths, which is useful on machines where the installs live elsewhere.
