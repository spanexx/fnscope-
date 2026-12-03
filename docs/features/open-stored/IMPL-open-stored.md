# IMPL — open the stored workspace (0.5.0)

## CLI

- `crates/fnscope-cli/src/main.rs`
  - `run_open` takes `target_dir: Option<PathBuf>`.
  - A configured workspace/scope still scans its plan and serves it.
  - No workspace and no target -> `launch::stored_workspace_config`.
  - A target -> existing scan-then-serve path.
  - The final serve call goes through `launch::serve_with_browser`.
- `crates/fnscope-cli/src/launch.rs` (new)
  - `stored_workspace_config(store, bind, invoke_mode)` lists stored projects and
    builds `project-N` scopes with `project_root`, `display_root`, `label`, `note`
    and an empty manifest path.
  - Empty store returns the readable error.
  - `serve_with_browser` calls the server's ready callback, then serves.
  - `open_browser` chooses `cmd`, `open`, `cmd.exe` under WSL or `xdg-open`;
    non-TTY and `FNSCOPE_NO_OPEN` stay headless.
  - `browser_url` maps wildcard binds to loopback and brackets IPv6.
- `crates/fnscope-cli/src/cli.rs` is unchanged: `target_dir` was already optional.

## Server

- `crates/fnscope-server/src/workspace.rs`
  - `serve_workspace` delegates to `serve_workspace_with(config, on_ready)`.
  - `serve_workspace_with` calls `on_ready(&bind)` after a successful bind and
    before serving, so the CLI never opens a dead page.
  - Validation, store opening and the existing router are unchanged.
- `crates/fnscope-server/src/lib.rs` re-exports `serve_workspace_with`.

## Tests

- `browser_url` maps loopback, wildcard IPv4, IPv6 and wildcard IPv6.
- A two-project store produces two scopes, `project-1`/`project-2`, one default,
  no manifest path and a project root for each.
- An empty store returns the "no stored projects" error.

## Decisions

- **No flag.** Bare `open` is the database path; a target remains the scan path.
  A flag would leave the default as the old cwd scan, which is what the user
  rejected.
- **Stored mode is a snapshot.** No watcher: a missing root must not make the UI
  fail, and a rescan is the explicit refresh.
- **One scope per stored project.** The UI already switches scopes; no new page
  or API is needed.
- **Browser only after bind.** The ready callback prevents a failed port from
  opening an error page.
- **Process-bound server.** The server lives in `fnscope open`; there is no
  daemon to start or stop separately.
- **Label fallback.** A stored `display_root` of `.` or an empty label uses the
  project directory name, so a repo scanned from `.` appears as `fnscope`, not
  `.`. An explicit label still wins, and a real relative display root is kept.

## Version

`0.5.0`, additive to `0.4.0`. No graph schema, store schema, API route, invoke
behavior or assistant context changed. `fnscope open <path>` is unchanged.
