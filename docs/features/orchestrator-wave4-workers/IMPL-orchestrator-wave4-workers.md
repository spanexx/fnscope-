# IMPL — Wave 4 worker registry, leases and per-worker skill mix

Status: Implemented (Wave 4).

## Store (schema 41)

- `worker_profiles.rs`: `WorkerProfile`, built-in ids/constants, `seed_builtin_worker_profiles`,
  list/get/create/update/delete, validation and reserved names; seeded during `Store::open`.
- `worker_leases.rs`: `WorkerSkillSnapshot`, `WorkerAssignment`, `WorkerLease`; assignment CRUD,
  pause state, turn scorecard counters, concurrency lease acquire/active/release/release-all/count.
- `schema.sql`: `worker_profiles`, `worker_assignments`, `worker_leases`; schema version 41.

## Server

- `agent/subagents/spawn_config.rs`: resolves profile/args/model/thinking/allowed tools/skill mix
  via `effective_skills` with built-in/global fallback, builds role context suffix; concurrency cap
  lookup.
- `agent/subagents/mod.rs` + `tool_control.rs`: `agent.spawn` accepts `profile`/`skills`, acquires
  lease, snapshots assignment; `agent.inspect` returns assignment; new `agent.pause`/`agent.resume`;
  `ensure_worker` reacquires leases; close releases lease. Split tool methods into `tool_control.rs`
  and the session JSON view into `view.rs` to keep files under the 450-line cap.
- `agent/subagents/worker.rs`: startup releases stale leases; loop honours paused/cancelled state,
  records scorecard, appends profile/skill context, passes profile allowed tools, releases lease
  on exit; scoped recovery helper moved here.
- `agent/run/mod.rs`: removed child-scope dot guard so supervised workers can spawn nested workers.
- `goals_parts/worker_routes.rs`: `/api/worker-profiles` CRUD and `/api/scopes/{id}/workers` list
  with session state and scorecard, merged via `goals::strategy_router`.

## Verification

`cargo test -p fnscope-store --lib tests::part31`, subagents tests, full `verify-local.sh`, CI and
four-surface install/check are recorded in `VERIFY-orchestrator-wave4-workers.md`.
