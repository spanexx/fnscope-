# IMPL — system store

**Status:** implemented on `main` (0.2.0 work)
**Depends on:** `GRILL-system-store.txt`, `PRD-TRD-system-store.md`

## Phase 1 — store crate

- New crate `crates/fnscope-store` with `rusqlite` (`bundled`).
- `Store::open`, `open_default`, `default_path`, `upsert_graph`, `load_graph`,
  `load_graph_by_key`, `revision`, `list_projects`, `forget`,
  `load_enrich_cache`, `save_enrich_cache`.
- Schema v1 with normalized tables and `projects.revision`.
- Canonical root helper strips Windows verbatim prefixes and normalizes separators.
- Tests: round-trip, revision, cache, forget isolation.

## Phase 2 — server

- Additive `ScopeConfig.projectRoot` and `WorkspaceConfig.dbPath`.
- `ScopeRegistry` owns an optional `Arc<Store>`; `load` dispatches to the store and caches by
  project revision.
- `WorkspaceConfig::single_store` for one command-line project.
- `serve_workspace` preflights the database so a bad path fails at startup.
- Test: store-backed scope serves, then reloads after a revision bump.

## Phase 3 — enrichment

- `EnrichCacheStore` trait with `FileCache`.
- `CachedEnricher::with_cache`, `from_env_with_cache`, `from_env_with_cache_and_model`.
- CLI `StoreCache` adapter routes cache reads/writes into `enrich_cache`.
- `--out` keeps the file cache next to the manifest.

## Phase 4 — CLI

- `scan --out` is optional; default is the store.
- `--db` on `scan` and `open`; `FNSCOPE_DB` fallback.
- `open` scans into the store and serves through `single_store` / workspace `projectRoot`.
- New `projects` and `forget` commands.
- `watch::spawn_store_watcher` rescans changed scopes and upserts.
- Tests: no project `.fnscope`, `--out` file path, workspace store scan, CLI parsing.

## Phase 5 — docs and release

- README data-location, commands and no-repo-files wording.
- `docs/contract/rust-api.md` additive store section.
- STATUS/VERIFY, drift check, full gate, version 0.2.0 and release.

## Phase 6 - storage retention, cleanup and pages (issue #186)

- `store/retention.rs` + `store/retention_types.rs`: `RetentionPolicy` (age/count caps with
  defaults) and `RetentionReport`; `Store::{apply_retention, apply_retention_at,
  apply_retention_with, prune_storage, run_retention}` trim receipts, terminal claims,
  terminal waits/questions, delivered subagent messages, closed agent sessions, terminal
  worker assignments, released leases, host audit, stale enrich cache, old traces/events
  and oversized old payloads without touching assistant conversation history.
- `store/reclaim.rs`: new DBs set `auto_vacuum=INCREMENTAL` before first table; `DatabaseSpace`
  (`database_space`/`storage_stats`), bounded `reclaim_pages`/`reclaim_all_pages`,
  `compact_database`/`reclaim_database` and guarded `compact_if_needed`. Startup server/daemon
  preflight may compact old DBs only when free pages are large and mostly free.
- `store/session_cleanup.rs`: `delete_assistant_session_for_owner` now cleans all derived
  session/owner rows, descendant agent sessions, waits/questions, turns/journal, worker
  assignment/leases, subagent messages, REPL snapshots and receipts; helpers
  `assistant_session_ids_for_scope` / `repl_snapshot_keys_for_project`.
- `store/forget.rs`: adds watcher claims, worker assignments/leases, skill promotions and
  API workbench tables plus both canonical-root/derived scope aliases, then reclaims pages.
- Server: `agent/waits.rs` + `agent/wait_tasks.rs` cancellation registry/timeouts/bounded
  command output; `agent/maintenance.rs` startup + 6h retention/reclaim loop; remove-scope
  clears rescan maps, terminals, waits, subagent/REPL workers and watcher wakes; watcher reset
  cancels session waits/workers/REPL workers; `RescanCoordinator::forget_scope` and
  `SessionRegistry::remove_for_scope`.

## Gates

- `cargo fmt --all -- --check`
- `cargo test --workspace`
- `bash scripts/test-all.sh`
- `bash scripts/check-culture.sh --self-test` and `bash scripts/check-culture.sh`
- `bash docs/features/workspace-ui/simulate.sh`
- Store end-to-end: scan, serve single, serve workspace, forget.

## Privacy follow-up (2027-01-02)

- `store/durability_journal.rs` (issue #185, contract §78): `durability_journal` payloads are
  redacted at append (`prompt-only` keys and `data:image/` URLs removed), terminal turns retain
  one bounded summary row (400-char strings, 24-hour retention), and `Store::open` prunes orphan
  and old terminal rows. Tests in `tests/durability_journal_tests.rs`.
## Addendum 2027-01-02 — skill reads stay filesystem read-only

- `Store::list_skills`/`get_skill` no longer write built-in skill files; builtins resolve in
  memory through `builtin_skill`, `builtin_skills` and `effective_skills`.
- New `skill_materialization.rs` owns explicit selected-skill materialization
  (`Store::materialize_skill`) and owned-only cleanup
  (`Store::cleanup_materialized_builtin_skills`); user-edited/unowned files stay untouched.
- Store tests in `tests/part09.rs` and `tests/part22.rs` cover read-only list/get, selected
  materialization and cleanup; browser/test lanes open a scratch `sample_app` copy.

## Risks

- SQLite WAL over `/mnt/c` is unsupported for a shared Windows/WSL database; separate data
  directories are the default.
- N+1 child queries when loading a graph; acceptable for the current store, optimizable later.
- A schema change after v1 needs a migration; `meta.schema_version` is the seam.
