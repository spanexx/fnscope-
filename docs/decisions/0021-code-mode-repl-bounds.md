# 0021 - Bounded Code Mode REPL workers and snapshot cleanup

Status: accepted 2027-01-02.

## Context

The persistent Code Mode REPL kept a process-global `HashMap<(engine_id, session_id),
WorkerHandle>` with no idle timeout, no size bound and no lifecycle removal. Every entry
held an 8 MB worker thread blocked forever on its channel plus a QuickJS runtime allowed
256 MB. `repl_snapshots` rows were written after every `code.run` with no size cap and were
never deleted when a session reset, watcher reset, or project removal happened, so the
"bounded warm interpreter per session" promise was not true (drift D-166).

## Decisions

- Move the worker map into `code_repl/pool.rs` with `MAX_WARM_WORKERS = 4` and
  `WORKER_IDLE_TTL = 10 minutes`. Workers use `recv_timeout` so an idle thread exits and
  drops its QuickJS runtime; the map sweep also removes expired idle entries before use.
- On capacity, evict the least-recently-used entry preferring idle workers (`busy == 0`).
  Busy entries are evicted only when no idle slot exists; dropping a sender lets an
  in-flight request finish on its generation and the thread exits afterward.
- Expose `code_repl::{shutdown_all, evict_session, evict_project}` and wire them to server
  shutdown (`EngineRegistry::shutdown_all`), assistant session reset, watcher reset, and
  project removal (`EngineRegistry::cleanup_project`).
- Cap snapshots at `MAX_REPL_SNAPSHOT_BYTES = 512 KiB` in `fnscope-store`. `put_repl_snapshot`
  rejects oversized rows, the worker skips them with a `code.repl_snapshot` trace, and
  restore skips oversized legacy rows.
- Store lifecycle deletes every engine snapshot for an assistant session
  (`session_id = ?1` or `engine:session_id` suffix): `reset_assistant_focus`,
  `delete_assistant_session_for_owner`, and `forget`; add
  `delete_repl_snapshots_for_session` for the same all-engine deletion.

## Why

Four warm 256 MB-capped interpreters are enough for active sessions while staying small on
a local workstation; 10 minutes covers typical think time between turns without retaining
inactive projects. A 512 KiB snapshot keeps session restore cheap and prevents one large
object from bloating the store. Deleting snapshots in the store inside the same transaction
as the session reset/delete/forget keeps `repl_snapshots` free of orphans even when the
server route is not the caller.

## Consequences

- Warm-session restore semantics are unchanged: active sessions keep their interpreter,
  and restarts restore the persisted snapshot when within the cap.
- Oversized snapshots do not overwrite the last accepted row; the next worker restart
  restores that accepted snapshot.
- Pool bounds, idle/LRU eviction, shutdown, snapshot deletion/cap, and lifecycle hooks are
  covered by pool, store, REPL, and server route tests; the full gate run remains
  orchestrator-owned. Test builds raise the pool cap to 128 so parallel `CodeHarness`
  tests keep their own warm workers, while the pool unit test exercises the production
  limit of 4 and production builds keep `MAX_WARM_WORKERS = 4`.
