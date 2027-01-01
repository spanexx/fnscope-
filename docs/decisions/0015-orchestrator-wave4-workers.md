# 0015 - Wave 4 worker registry, concurrency leases and per-worker skill mix

Status: accepted 2027-01-02.

## Context

Wave 3 gave the orchestrator global skills. Wave 4 needed a worker registry/specialist profiles,
durable concurrency leases and scorecards, per-worker skill mix, pause/resume and nested worker
spawning (docs/orchestrator-master-spec.md:162-183,306,336).

## Decisions

- Schema 41 adds `worker_profiles`, `worker_assignments` and `worker_leases`; built-in `Review`,
  `Implement` and `Research` profiles seed once and stay read-only; custom profiles are CRUD via
  `/api/worker-profiles`.
- `agent.spawn` accepts `profile` and `skills`; resolves profile defaults and Wave 3 effective
  skills (builtin < global < project), snapshots instructions/allowed tools/skills into the
  assignment, and rejects unknown refs before queueing.
- Worker leases cap active workers (profile/default maxConcurrent clamp 1..16), release on
  idle/exit/pause/close and startup recovery; assignments expose turns/failures/scorecard through
  inspect and `/api/scopes/{id}/workers`.
- New `agent.pause`/`agent.resume` tools; supervised workers can spawn nested sub-agents (dot guard
  removed); worker loop honours paused state and records scorecard.

## Why

Specialist roles and concurrency bounds must be durable and observable before workers can run
unattended; resolving skills through the Wave 3 precedence layer keeps one source of truth.
New tables avoid breaking the ubiquitous `AgentSession` struct fixtures while giving every worker
an auditable assignment row.

## Consequences

- Spawns now require a free lease slot; overflow fails with a clear concurrency-limit error.
- Profile allowed tools are passed into the worker run; profile instructions and skill mix are
  appended to worker context.
- Deferred to later hardening: independent per-worker backend/history, git worktree/branch leases,
  and reactive parent wait.
