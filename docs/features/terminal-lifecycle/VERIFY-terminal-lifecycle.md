# VERIFY — terminal session lifecycle and cleanup

## Automated coverage added

- `crates/fnscope-server/src/terminal/registry_tests.rs`:
  - oldest exited eviction at a full cap; all-live cap refuses;
  - background TTL reaping and per-session retire grace;
  - `remove_for_project` kills the bound session only; `shutdown_all` kills and
    clears every session;
  - Unix process-tree kill reaches background children in the PTY group.
- `crates/fnscope-server/src/agent/tools/terminal_tests.rs`:
  - `MAX_SESSIONS + 2` sequential `terminal.run` commands succeed;
  - a finished agent command retires after the short grace.
- `crates/fnscope-server/src/agent/tools/terminal_close_tests.rs`:
  - `terminal.close` kills/removes a live session, rejects missing/unknown ids,
    and advertises `sessionId` as required.
- `crates/fnscope-server/src/tests/part32.rs`:
  - HTTP cap eviction respects oldest-exited order; live-only cap stays 400;
  - project removal kills owned terminal sessions;
  - workspace server shutdown kills owned terminal sessions.
- `crates/fnscope-server/src/tests/part01.rs` and
  `agent/run/tests_parts/details.rs`: manifest origin/permission and golden
  catalog include `terminal.close`.
- `ui/scripts/test-lib.mjs`: reconcile drops reaped tabs and watcher list locks
  `terminal.close`.

## Browser lane (pending orchestrator)

With a fresh DB, open the terminal dock on a user shell, run more than one
assistant shell command so agent tabs appear and then exit, and wait past the
short grace plus two 1.5 s polls. Expected: the tab strip shows only the live
user shell (no accumulating stale agent tabs), `/api/terminal/sessions` length
stays bounded, and the console is clean.

## Risks / compile assumptions

- Rust tests/builds were not run in the agent worktree per the parallel-work
  rule; orchestrator gates must run `cargo fmt --all -- --check`, full workspace
  tests, UI checks/tests, UI rebuild, modularity and culture.
- Windows `taskkill /T /F` teardown is compile-checked only on the WSL Unix lane;
  the reference desktop surface still needs its normal rebuild/check.
- Live idle user shells are intentionally not TTL-reaped (only exited sessions
  expire or are evicted) so long-running servers stay alive.
