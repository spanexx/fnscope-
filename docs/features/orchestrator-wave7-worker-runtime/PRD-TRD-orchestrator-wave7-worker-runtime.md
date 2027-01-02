# PRD-TRD — Wave 7 independent worker runtime and bounded wait

Status: Implemented (Wave 7, 2027-01-02). Contract §74; decision 0018; drift D-160.
Schema unchanged at 42.

## Problem

Wave 4 delivered worker profiles, skill mix and leases, but worker turns still ran with an empty
history and the parent backend, so `model`/`thinking` snapshots were never applied and a worker
could not continue its own conversation across `agent.send` follow-ups. The parent also had no
way to wait for a worker result except polling `agent.inspect` in later turns.

## Requirements

- Build each worker turn's history from its own durable `subagent_messages`: prior delivered
  parent prompts become user messages, prior worker replies become assistant messages; exclude
  the current prompt and queued messages.
- Add `AssistantBackend::worker_backend(model, thinking)` with a default `None`; implement it
  for `OpenAiAssistant` with isolated model/thinking normalization, fresh session id and fresh
  usage slot. Worker loop uses it for stored session model/thinking and falls back to the shared
  parent backend when the backend cannot retarget.
- Add `agent.wait { sessionId, timeoutSeconds? }` to the sub-agent control tools; bounded poll
  (default 30s, max 300s) returning status, timeout flag, active flag, latest worker reply and
  reply count without model calls or queue mutation.
- Keep schema 42 and all existing spawn/send/inspect/compact/pause/resume/close behavior intact.

## Acceptance

1. First worker turn has empty history; a follow-up `agent.send` turn sees its own prior user
   prompt and worker reply, not parent history or the current prompt.
2. A worker with model/thinking override uses a retargeted backend when the provider supports
   it; backends without support fall back to the shared backend.
3. `agent.wait` returns the finished worker's latest reply promptly and reports `timedOut: true`
   when the bound expires.
4. Full `verify-local.sh`, CI and surfaces pass.
