# IMPL — terminal session lifecycle and cleanup

## Changes

- `crates/fnscope-server/src/terminal/mod.rs` — `SessionRegistry` owns the
  reaper weak handle, policy and max cap; background sweeper, lazy prune on
  create/list/get, oldest-exited eviction at cap, `remove_for_project`,
  `shutdown_all`, `Drop`; tests moved to sibling `registry_tests.rs`.
- `crates/fnscope-server/src/terminal/lifecycle.rs` — new `LifecyclePolicy`
  constants/defaults and pure expiry/pruning helpers.
- `crates/fnscope-server/src/terminal/session_parts/core.rs` — `cwd`,
  `exited_at` and `retire_grace` fields on `Session`.
- `crates/fnscope-server/src/terminal/session_parts/helpers.rs` — canonical cwd
  capture, exit timestamp, `cwd`/`exited_at`/retire-grace accessors; kill moved
  out to keep the file under its cap.
- `crates/fnscope-server/src/terminal/session_parts/process_tree.rs` — new
  process-tree kill: Unix `killpg` + bounded wait, Windows `taskkill /T /F` +
  child kill/wait.
- `crates/fnscope-server/src/agent/tools/terminal.rs` — one-off agent command
  sessions set a 1.2 s result grace.
- `crates/fnscope-server/src/agent/tools/terminal_close.rs` +
  `terminal_close_tests.rs` — `TerminalCloseTool` and tests.
- `crates/fnscope-server/src/agent/run/registry.rs` — registers
  `TerminalCloseTool` beside `TerminalRunTool` for every non-annotation registry.
- `crates/fnscope-server/src/agent/catalog_terminal.rs` — terminal tool schemas
  moved out of `catalog.rs` and extended with `terminal.close`; catalog extends
  the new module (debt ceiling tightened 1032 -> 994).
- `crates/fnscope-server/src/agent/guidance.rs` — shared shell rules mention
  `terminal.close` and automatic retirement.
- `crates/fnscope-server/src/agent/permission.rs`,
  `crates/fnscope-agent/src/permission.rs`,
  `crates/fnscope-server/src/agent/opencode.rs` — `terminal.close` is mutating
  and asks in build/limited/OpenCode; plan/read-only deny it.
- `crates/fnscope-agent/src/controller/labels.rs` — close action/permission
  labels and session resource.
- `crates/fnscope-server/src/workspace.rs` — `WorkspaceServer::shutdown` calls
  `terminal.shutdown_all()` (line ceiling preserved).
- `crates/fnscope-server/src/workspace_scope_routes.rs` — successful project
  removal calls `remove_for_project`.
- `ui/src/terminal/tabs.ts`, `ui/src/terminal/useTerminalSessions.ts`,
  `ui/src/watchers/tools.ts`, `ui/src/assistant/toolVerbs.ts` — authoritative
  merge/drop of reaped tabs, watcher mutating list and verb label.
- Tests: `terminal/registry_tests.rs`, `agent/tools/terminal_close_tests.rs`,
  `agent/tools/terminal_tests.rs` (34 sequential commands, auto-retire),
  `tests/part32.rs` (cap eviction, project removal, shutdown), `tests/part01.rs`
  + `agent/run/tests_parts/details.rs` manifest updates,
  `ui/scripts/test-lib.mjs` reconcile and watcher assertions.

## Decisions

- Eviction order is oldest-started exited session, matching the registry list order.
- Only exited sessions expire; live open shells survive until explicit close or
  process exit, so long-running servers/tests are never killed by a timer.
- `terminal.close` is server-owned (not a UI bridge command) so it works in the
  built-in loop, MCP bridge and Code Mode without a browser round trip.

## Gate

`cargo fmt --all -- --check`, workspace/server tests, `npm --prefix ui test`,
`node ui/scripts/check-ui.mjs`, `bash ui/build.sh`,
`bash scripts/check-modularity.sh`, `bash scripts/check-culture.sh`, plus the
browser lane recorded in `VERIFY-terminal-lifecycle.md` (orchestrator run).
