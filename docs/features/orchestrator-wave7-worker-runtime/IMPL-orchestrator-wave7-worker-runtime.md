# IMPL — Wave 7 independent worker runtime and bounded wait

Status: Implemented (Wave 7).

- `crates/fnscope-server/src/assistant.rs`: additive `AssistantBackend::worker_backend` trait
  method (default `None`); `OpenAiAssistant` returns an isolated retargeted backend. Provider
  retarget helpers moved to `crates/fnscope-server/src/assistant_worker.rs` (with
  `with_thinking`/`apply_model_options`/`apply_output_limit`) to stay under the `assistant.rs`
  modularity ceiling; `scripts/modularity-debt.txt` tightened 2940 -> 2923.
- `crates/fnscope-server/src/agent/subagents/worker.rs`: `worker_history` reconstructs delivered
  prior parent/subagent messages (excluding current/queued) into user/assistant history;
  worker turn selects `runtime.backend.worker_backend(session.model, session.thinking)` with
  fallback to the shared backend and passes the history into `execute_scope_with_ui`.
- `crates/fnscope-server/src/agent/subagents/mod.rs` + `tool_control.rs`: register and expose
  `agent.wait`, a bounded poll (default 30s, clamp 0..300s) returning session/status/timedOut/
  active/latestReply/replyCount; no model call, no queue mutation, no durable wait row.
- `crates/fnscope-server/src/agent/subagents/tests.rs` + `worker_runtime_tests.rs`: history unit
  test, real worker-thread test covering retargeted model/thinking backend, own history across
  `agent.send` and `agent.wait`, and a timeout test with a blocked worker; `assistant_worker.rs`
  covers retargeting and usage isolation.
- No schema bump; `STORE_SCHEMA_VERSION` remains 42.

Verification: focused subagents and assistant tests, full gates and surface install recorded in
`VERIFY-orchestrator-wave7-worker-runtime.md`.
