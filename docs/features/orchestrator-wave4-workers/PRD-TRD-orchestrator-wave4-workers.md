# PRD-TRD — Wave 4 worker registry, leases and per-worker skill mix

Status: Implemented (Wave 4, 2027-01-02). Contract §71; decision 0015; drift D-157.

## Problem

Durable sub-agents existed but had no specialist registry, concurrency bound, durable lease or
scorecard; they could not take a per-worker skill mix, could not pause/resume, and could not spawn
nested workers because the scope-id dot guard disabled sub-agent tooling for child scopes.

## Requirements

- **Worker profiles (schema 41):** global `worker_profiles` with built-in `review`, `implement` and
  `research` profiles; custom profile CRUD (`wprof_<hex>`); fields for instructions, subagent type,
  model, thinking, skills, allowed tools, maxConcurrent (clamped 1..16); built-ins immutable;
  `/api/worker-profiles` HTTP CRUD.
- **Assignments + scorecard:** per-session `worker_assignments` snapshot profile instructions,
  allowed tools and resolved skills; track status, paused, lease key, turns started/completed,
  failures, last error/run instant; `agent.inspect` and `/api/scopes/{id}/workers` expose it.
- **Concurrency leases:** `worker_leases` with active-count cap; acquire on spawn/follow-up,
  release on idle/exit/close/pause and startup recovery.
- **Per-worker skill mix:** `agent.spawn` accepts `profile` and `skills`; resolve via Wave 3
  effective precedence, reject unknown refs before queueing, append profile/skill context in the
  worker loop, and enforce profile allowed-tools allowlist when non-empty.
- **Control + nesting:** `agent.pause`/`agent.resume` tools; supervised workers can spawn nested
  sub-agents (dot guard removed); worker loop honours paused state.

## Acceptance

1. Built-in profiles seed once; custom profile create/update/delete and reserved names work.
2. Spawn with profile/skills snapshots profile, allowed tools and skill provenance; second spawn at
   maxConcurrent 1 fails with concurrency limit; close releases lease.
3. Pause/resume toggles paused state and status; scorecard increments turns/failures/error.
4. Existing spawn/send/inspect/compact/close lifecycle and recovery tests still pass.
