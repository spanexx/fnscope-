# 0018 - Wave 7 independent worker runtime and bounded wait

Status: accepted 2027-01-02.

## Context

Wave 4 added worker profiles, leases and skill snapshots, but worker execution still passed an
empty history and reused the parent backend, so stored model/thinking values were not applied
and follow-up work had no worker-owned transcript. Parents also had no reactive wait and had to
poll `agent.inspect` across turns (master spec risks 1 and 7; Wave 4 remaining work).

## Decisions

- Worker history is rebuilt per turn from delivered `subagent_messages` entries before the current
  prompt (`parent` -> user, `subagent` -> assistant), excluding queued/current messages.
- `AssistantBackend::worker_backend` is an additive trait seam (default `None`). `OpenAiAssistant`
  implements an isolated retargeted copy applying normalized model/thinking, a fresh session id
  and its own usage slot; the worker loop falls back to the shared backend when unsupported.
- `agent.wait` provides bounded in-turn reactive waiting (default 30s, max 300s) returning status,
  timeout/active flags, latest worker reply and reply count without model calls or queue changes.
- Schema stays 42; git worktree/branch locks and durable worker wait rows are deferred and
  documented as not present.

## Why

This closes the transcript/model/wait gaps with small, tested seams, keeps provider/fake backend
compatibility, and avoids risky worktree automation in the same change.

## Consequences

- Built-in workers honour per-worker model/thinking overrides and continue their own durable
  conversation across follow-ups.
- Parents can wait for a worker synchronously for a bounded time; long-lived/cross-turn waits,
  worktree isolation and branch locking remain future work.
