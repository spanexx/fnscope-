# VERIFY: Project Blueprint & Stack Selection

**Slug:** blueprint-project
**Status:** PASS
**Date:** 2026-12-08
**Feature:** 1 of the visual system-architect direction

This is the recorded evidence for the pack. Every marker below was produced by the
command named next to it on the fixed tree; nothing is quoted from memory.

## Gates

| Check | Command | Result |
|---|---|---|
| Formatting | `cargo fmt --all -- --check` | `FMT_CHECK_STATUS=0` |
| Rust tests | `cargo test --workspace` | **405 passed, 0 failed** (CLI 55, core 17, scan 7, enrich 12, model 15, parser 176, server 111, store 12) |
| UI helper tests | `npm --prefix ui test` | **27 passed, 0 failed** |
| UI source/assets | `node ui/scripts/check-ui.mjs` | `UI_CHECK_OK (89 source files)` |
| Culture | `bash scripts/check-culture.sh` | `CULTURE_OK` |
| End to end | `bash docs/features/blueprint-project/simulate.sh` | `BLUEPRINT_SIM_OK` |
| Windows build | `cargo build -p fnscope --target x86_64-pc-windows-gnu` | `EXIT=0` |

One intermediate `cargo test --workspace` run failed 31 server tests with
`No space left on device` in `/tmp` (a 1.9 GB tmpfs). The Go/Rust harness temp target was
cleared (`rm -rf /tmp/fnscope-rust-target`), `/tmp` returned to 1% used, and the same command
then passed 405/405. The failure was environmental, not a code regression; it is recorded here
instead of being hidden.

## Scenario Evidence

1. **CLI create** — the sim creates `$TMP/demo` with TypeScript / NestJS /
   PostgreSQL + Prisma and asserts `ok:true`, the scope id, the folder, and an empty graph.
2. **HTTP create** — the sim POSTs `/api/workspace/create`, then reads `/api/scopes` and
   `/api/scopes/{id}/blueprint`; the new scope appears without a restart.
3. **Freeform stack** — the sim creates an Elixir / Phoenix / SurrealDB project and asserts
   all three values survive. The browser picked the **Rust + Axum** preset, then edited the
   database to `SurrealDB`; the request carried `language: Rust`, `framework: Axum`,
   `database: SurrealDB`.
4. **Missing runtime** — `FNSCOPE_CARGO=<absent>` makes `fnscope env --json` report
   `cargo.ready:false`, and a Rust project is still created successfully.
5. **Empty workspace** — a fresh Windows build on `127.0.0.1:4333` rendered
   **Welcome to fnscope** with a **New project** action and no console errors;
   `/api/scopes` returned an empty list rather than triggering the legacy graph fallback.
6. **Empty project** — after creating `demo-app`, the canvas rendered
   **This scope is empty**, the explorer showed `0 functions · 0 files`, and the footer showed
   `EMPTY`. The state follows the corrected action: **Open folder and scan** on desktop,
   `fnscope open <path>` guidance in the browser, and no duplicate **New project** button.
7. **MCP** — the sim drives `initialize`, `tools/list`, and `tools/call` for
   `create_project`, `get_project_blueprint`, `list_projects` and `probe_environment` over
   stdio, then reads the project over HTTP.
8. **Rescan** — the sim creates a blueprint on `tests/fixtures/sample_app`, runs
   `fnscope scan` on the same tree, and `GET /api/workspace/blueprint?path=...` still returns
   the blueprint. A store unit test also proves an existing graph is not erased.
9. **Unsafe path** — a CLI `--name ../escape` exits non-zero and the HTTP route returns 400;
   neither creates a directory outside the temp root.
10. **Duplicate create** — a second create for the same path returns the same `scopeId` and
    the blueprint's framework changes from NestJS to Fastify.
11. **Running desktop server** — a server wrote `fnscope.db.server.json` with
    `{"db":...,"pid":13460,"port":4333}`; a separate CLI `create` forwarded to that pid; the
    open browser showed `agent-live` in the scope switcher after the 3 s poll while
    `demo-app` stayed selected. The sim asserts the marker is removed after a graceful MCP
    shutdown.

## Not Covered / Known Limits

- Two processes that start in the same instant can both see no marker and both bind; the
  last writer owns the marker. A lock file is the next hardening step. The normal single
  desktop host is unaffected.
- The UI "live" update is a 3 s poll plus the server's registry refresh, not a push channel.
- The browser check used a fresh empty store and one created project; it did not exercise
  every preset or a real framework install (no install is a non-goal).
- Release packaging/signing is not part of Feature 1; the Windows build is a debug binary.

## Follow-up fix: probe console flash (2026-12-08)

The installed New Project dialog briefly opened a terminal while the Local tools probe ran.
Cause: the probe starts `node`, `python` and `docker` with `--version`; Windows creates a
console window for every console child spawned by a GUI process. Fix: `version_command` sets
`CREATE_NO_WINDOW` (`0x0800_0000`) on Windows before spawning. The badges and versions are
unchanged.

Verified by: `cargo fmt --all -- --check`, **405 tests**, the Windows cross-build, and a
rebuilt/installed desktop app (`48152914967`). On the installed build, `/api/env/probe` still
reports Node `v24.20.0`, Python ready, Docker ready, Go/Cargo not detected. The visible
console no longer appears; the user can reopen the dialog to confirm visually.

## Follow-up fix: empty-project action (2026-12-08)

An existing empty project showed **New project** in both the top bar and the canvas, so it
offered to create a second project from a project that already existed. The canvas empty state
now offers **Open folder and scan** on desktop (the next step for that project) and shows
`fnscope open <path>` guidance in the browser, where the native picker is unavailable. The top
bar keeps the global **New project** action; the zero-project welcome state keeps it too.

Verified by: the UI build, 27 UI helper tests, `UI_CHECK_OK (89 source files)`, and the installed
native build (`342c559`, installer run `48156851762`). The native `shared1` scope shows
**This scope is empty**, the scan action, and only the top-bar **New project** button; the
browser view shows the CLI guidance and no duplicate action.

## Verdict

Pass. All eleven behavioral scenarios have scripted or browser evidence. D-16 is closed in
`docs/drift.md`. The next feature (Schema blocks) starts from this additive base.
