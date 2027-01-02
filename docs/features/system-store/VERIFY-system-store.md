# VERIFY — system store (0.2.0)

**Status:** implemented and released as `v0.2.0`.

## Evidence

| Check | Command | Result |
| --- | --- | --- |
| Format | `cargo fmt --all -- --check` | clean |
| Workspace tests | `cargo test --workspace` | 278 passed, 0 failed |
| Store | `cargo test -p fnscope-store` | 3 passed |
| Server | `cargo test -p fnscope-server` | 27 passed (includes store-backed scope) |
| CLI | `cargo test -p fnscope` | 30 passed (includes no-repo-file and workspace store tests) |
| Full gate | `bash scripts/test-all.sh` | `ALL_TESTS_OK` |
| Culture | `bash scripts/check-culture.sh` | `CULTURE_OK` |
| Workspace sim | `bash docs/features/workspace-ui/simulate.sh` | `WORKSPACE_SIM_OK` |
| CI matrix | GitHub Actions run on `884b4f4` | Linux, Windows x64, macOS x64 + ARM green |
| Release | `v0.2.0` workflow | four archives + `SHA256SUMS`; checksums verified |
| Install | downloaded Linux archive | `fnscope 0.2.0`; store scan wrote no `.fnscope` |

End-to-end run of the real binary:

- `fnscope scan tests/fixtures/workspace/alpha --db <tmp>` printed
  `stored 2 functions in 1 files` and left no `.fnscope` in the project.
- `fnscope projects --db <tmp>` listed the canonical root and counts.
- `fnscope open ... --no-watch` served `/api/scopes` and `/api/fn-graph.json` from the store.
- A workspace open listed `alpha` and `beta` and served their graphs from the store.
- `fnscope forget alpha --db <tmp>` removed only alpha; beta remained.

## Storage retention, cleanup and reclaim (issue #186)

Status: implemented in the delegated `fix/issue-186-storage-retention-cleanup` worktree;
orchestrator runs the gates and records their output.

- Store tests cover retention age/count bounds (including recent-row caps), assistant history
  preservation, stale enrich cache removal, old payload truncation, complete project forget,
  watcher-session deletion cleanup, new-DB incremental auto-vacuum and one-time legacy
  compaction with row preservation.
- Server tests cover bounded/timed-out command waits, bounded output reads, wait-task
  cancellation, rescan scope-map cleanup and terminal scope removal.
- Implementation map: `retention.rs`/`retention_types.rs`, `reclaim.rs`, `session_cleanup.rs`,
  `forget.rs`, `schema.sql` indexes, `agent/waits.rs` + `agent/wait_tasks.rs`,
  `agent/maintenance.rs`, `rescan.rs`, `terminal/mod.rs`, `code_repl.rs`, `subagents/mod.rs`,
  `workspace_scope_routes.rs`, `watcher_delivery_routes.rs`, `workspace.rs`.

## Known limits

- The store is per OS user; Windows and WSL keep separate databases unless `FNSCOPE_DB` points
  both at the same file. SQLite WAL over `/mnt/c` is not recommended.
- User-visible conversation history is intentionally not pruned by default; an explicit
  retention setting remains future work.
- Graph loading is N+1 by child table; fine at current sizes, a future optimization.
- Existing `.fnscope` files remain readable, but the default workflow no longer creates them.
