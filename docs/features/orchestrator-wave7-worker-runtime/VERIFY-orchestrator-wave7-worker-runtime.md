# VERIFY — Wave 7 independent worker runtime and bounded wait

Status: verified by Wave 7 implementation gates (2027-01-02).

## Checks recorded

| Check | Command (WSL Debian repo root) | Result |
| --- | --- | --- |
| Subagent suite | `cargo test -p fnscope-server --lib agent::subagents:: -- --test-threads=1` | 6 passed |
| Worker backend retarget | `cargo test -p fnscope-server --lib assistant::assistant_worker::tests -- --test-threads=1` | 1 passed |
| Modularity | `bash scripts/check-modularity.sh` | `MODULARITY_OK` (57 debt entries; `assistant.rs` ceiling tightened to 2923) |
| Full local verification | `bash scripts/verify-local.sh` | recorded in final integration report |
| Four surfaces | Desktop workflow artifacts + WSL/Windows CLI + Tauri install, `bash scripts/check-surfaces.sh` | recorded after integration |

## Coverage added

- `worker_history_keeps_only_delivered_worker_messages`: only prior delivered parent/subagent
  messages become user/assistant history; current prompt and queued messages are excluded.
- `worker_runs_with_own_history_model_backend_and_bounded_wait`: real worker thread executes
  with a retargeted `worker-model/high` backend, returns through `agent.wait`, then a follow-up
  `agent.send` runs with the worker's own prior transcript (user prompt + assistant reply).
- `worker_variant_retargets_model_thinking_and_isolates_usage`: model/thinking normalization,
  fresh session id, preserved provider config and usage isolation; default trait returns `None`.
- `agent_wait_times_out_while_worker_is_still_running`: bounded `agent.wait` reports
  `timedOut: true` with timeout 0 and then returns `timedOut: false` with the final reply once the
  blocked worker is released.

## Honest limits

- `agent.wait` is bounded in-turn polling, not a durable wait row or cross-turn parent wake.
- Git worktree/branch locks and worker-specific worktrees are deferred to a later wave.
- External/fake backends that cannot retarget share the parent backend; the override stays
  recorded on the worker session/assignment.
