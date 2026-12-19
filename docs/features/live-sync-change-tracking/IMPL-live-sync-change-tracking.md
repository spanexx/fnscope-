# IMPL — live sync, fnscope-owned change tracking and visual change effects

Pack: `live-sync-change-tracking`
Route: feature-pipeline
Worktree: `feature/live-sync-change-tracking` (stacked on `feature/assistant-reply-meta`)
Contract: `docs/contract/rust-api.md` §51

## Phase 1a — Store ledger (schema 25) [delegated: store slice]
- [x] `STORE_SCHEMA_VERSION = 25`; tables + indexes + forget cleanup + retention.
- [x] `GraphChangeEvent`, `GraphFunctionChange`, `GraphChangeSummary` types.
- [x] `upsert_graph_from` with in-transaction diff; `upsert_graph` keeps its
      `ProjectSummary` return by mapping the summary.
- [x] No-op detection (no rows + equal counts = no rewrite, no revision bump).
- [x] `list_project_changes`, `mark_project_changes_reviewed`.
- [x] Bounded unified diff + line counts + step LCS helper, all unit-tested.

## Phase 1b — Rescan coordinator and triggers [server slice]
- [x] `crates/fnscope-core/src/scan.rs`: public `walk_source_files`; `collect_files` uses it.
- [x] `crates/fnscope-server/src/rescan.rs`: `RescanCoordinator`, `GraphChanged`,
      per-scope single-flight/coalescing, full pipeline, timing log.
- [x] `WorkspaceConfig.watch`; `WorkspaceServer::start` builds the coordinator and the
      watcher; `shutdown` stops it.
- [x] Route every trigger through the coordinator (refresh, open, generate, write/patch,
      scanProject, generateCode, Change Blueprint apply, agent hooks).
- [x] OpenCode: handle `file.edited`/`file.watcher.updated`; rescan before
      `WorkspaceInvalidated`; source `tool`/`shell`/`agent`.
- [x] Built-in and external: one coordinator check before sealing.
- [x] HTTP changes routes.

## Phase 2 — Server watcher and scope SSE [server slice]
- [x] `crates/fnscope-server/src/watcher.rs`: filtered poll every 750 ms, 300 ms settle,
      baseline skip, stop flag; one thread for all stored scopes.
- [x] `GET /api/scopes/{id}/events` with `event: graph` and 15 s heartbeat.
- [x] CLI: `--no-watch` feeds `WorkspaceConfig.watch`; remove `watch.rs` spawning.

## Phase 3 — UI change state and visuals [delegated: UI slice]
- [x] Types, API helpers, pure `changeFeed.ts`.
- [x] App subscription/hydration/merge/pulse/review/jump.
- [x] NodeView badges + pulse; Story/StepList/DraftStory highlights via
      `changedStepIds`.
- [x] Diff popover with Mark reviewed / Clear all.
- [x] Toast action.
- [x] UI tests for `changeFeed.ts`.

## Phase 4 — Reconcile and gates
- [x] `simulate.mjs` -> `SIM_OK` (18 scenarios).
- [x] Final gate suite: fmt, workspace tests (server 334, store 78), UI 183, UI check 176 files, culture OK.
- [ ] VERIFY + ledger entry, drift check, PR on the stack.
