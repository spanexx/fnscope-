# Quick start

fnscope is a local-first inspector for functions. Point it at a source tree, scan it into a
local SQLite store, and open a workspace that shows a function's callers, steps, source,
returns and errors in one place. There is no account, no cloud service and no telemetry.

This page gets you from a clone to a running workspace. The exact command surface is in
[commands and flags](../reference/commands-and-flags.md); the UI is described in
[interface and views](interface-and-views.md).

## What you need

- **Rust 1.90 or newer** to build from source. The workspace declares `rust-version = "1.90"`.
- **A C toolchain** for the bundled SQLite build (`gcc` is enough on Linux).
- **A browser** for the browser surface. The native desktop app is optional.

The React UI is committed as `ui/dist` and embedded into the binary, so a normal build does
not need Node or a separate frontend install. Node is only used when you change the UI or
choose live Node invocation.

The easiest build lane is WSL Debian on Windows, where the Rust toolchain and `gcc` are
available. The same tree also builds on macOS and Linux.

## Build from source

From the repository root in WSL Debian, macOS or Linux:

```bash
cargo build --release -p fnscope
```

From Windows PowerShell, run the build through WSL and then use the resulting executable:

```powershell
wsl.exe -d Debian --exec bash -lc 'cargo build --release -p fnscope'
.\target\release\fnscope.exe --version
```

Running the built binary from PowerShell is fine. `cargo` is expected in the WSL lane here;
on macOS or Linux the same build command applies wherever Rust is installed.

To install the CLI on `PATH` instead of using `./target/release/fnscope`:

```bash
cargo install --path crates/fnscope-cli --locked --force --root ~/.local
```

The binary lands in `~/.local/bin`.

## First scan

The repository ships small fixtures that are safe to inspect:

```bash
./target/release/fnscope scan ./tests/fixtures/sample_app/src
./target/release/fnscope scan ./tests/fixtures/rust_app/src
./target/release/fnscope projects
```

`scan` prints how many functions, files, schemas and links it stored. All 16 supported file
suffixes are scanned by default, so a mixed-language tree works without extra flags. The scan
writes to the per-user SQLite store and creates no `.fnscope` directory inside the project.

`projects` lists what is already stored, with function and file counts, scan time and the
canonical root.

## Open the workspace

With no target, `fnscope` opens the stored workspace: every project in the database becomes a
scope, the most recently scanned project is selected, a private server starts and the default
browser opens.

```bash
./target/release/fnscope
```

`fnscope open` is the same command. To scan and serve one directory instead:

```bash
./target/release/fnscope ./tests/fixtures/sample_app/src
```

This is shorthand for `fnscope open ./tests/fixtures/sample_app/src`: it scans that directory
into the store, serves it and watches for edits. Open flags work at the top level too, so
`fnscope ./src --port 4311` and `fnscope open ./src --port 4311` are equivalent.

The server belongs to the process. Press `Ctrl-C` to stop it and release the port. Set
`FNSCOPE_NO_OPEN=1` to keep the browser closed in scripted runs.

## Choose a surface

There are three ways to use the same store and UI:

| Surface | Start it with | Notes |
| --- | --- | --- |
| Browser workspace | `fnscope` or `fnscope <path>` | Serves the embedded UI on `127.0.0.1:4310` by default and opens the browser. |
| WSL or native CLI | `fnscope scan`, `projects`, `schema`, `draft`, `check`, `generate`, `mcp` | Scriptable access to the same store. |
| Tauri desktop app | install and launch the desktop bundle | Native window around the same in-process server and UI. See [desktop (Tauri)](desktop-tauri.md). |

The desktop app currently uses simulated invocation; the browser surface supports the live
Node, Python, Go and Rust runners selected with `--invoke`.

## Where data lives

One SQLite database per OS user holds every scanned project:

| OS | Default database |
| --- | --- |
| Windows | `%LOCALAPPDATA%\fnscope\fnscope.db` |
| macOS | `~/Library/Application Support/fnscope/fnscope.db` |
| Linux | `$XDG_DATA_HOME/fnscope/fnscope.db` or `~/.local/share/fnscope/fnscope.db` |

Use `--db <FILE>` or `FNSCOPE_DB` to point at another file. Windows and WSL keep separate
databases by default. GitHub checkouts are cached under `<data dir>/repos` and can be moved
with `FNSCOPE_CACHE`.

Nothing is written into the scanned repository unless you ask for it: `scan --out <dir>`
still writes the portable `fn-graph.json` and optional `enrich-cache.json` artifacts.

## A useful first look

Once the workspace is open:

- Use the scope switcher to move between stored projects. Stored scopes have a trash icon
  that removes only the database project, never source files.
- Press `1` to `5` to switch between Story, 1-Hop, Split, Raw and Node views.
- Press `Ctrl+K` (or `/`) to search, and `Ctrl+Enter` to run the selected function in the
  invoke drawer.
- Press `Ctrl+J` to toggle the terminal dock.

The full tour is in [interface and views](interface-and-views.md).

## Install a release instead

Published builds bundle the UI and need no Rust toolchain. Archives exist for Windows x64,
macOS Apple Silicon, macOS Intel and Linux x64. Download the latest release, verify it
against `SHA256SUMS`, extract it and run `./fnscope --version`. Builds are unsigned, so
Windows SmartScreen and macOS quarantine may warn. The packaging and checksum process is
described in [RELEASING](../RELEASING.md).

## Next steps

- [Commands and flags](../reference/commands-and-flags.md) — every command, flag, config
  shape and environment variable.
- [Interface and views](interface-and-views.md) — views, blueprint canvas, invoke drawer,
  terminal, assistant and themes.
- [Assistant and AI](assistant-and-ai.md) — provider setup, modes, permissions, tools and
  session memory.
- [Languages and parsers](../reference/languages-and-parsers.md) — supported suffixes and
  extraction rules.
- [Architecture and development](../reference/architecture-and-development.md) — crate map,
  gates and release workflow.

## Troubleshooting

- **Port already in use.** Pass `--port <PORT>`, or stop the process that owns `4310`.
- **The browser does not open.** The server still started; open the printed loopback URL
  manually, or use `FNSCOPE_NO_OPEN=1` deliberately in scripts.
- **A command edits a different store than the UI.** Both sides must use the same `--db` or
  `FNSCOPE_DB`. Windows and WSL otherwise use different defaults.
- **A running server has an older UI.** The CLI only reuses a server whose `/api/health`
  version and UI hash match its own. Restart the server after rebuilding.
- **New UI changes do not appear in the desktop app.** The app embeds its own copy of the UI.
  Rebuild and reinstall it; a refreshed browser tab is not enough. See
  [surface checklist](../workflows/surface-checklist.md).
