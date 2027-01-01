# IMPL — Wave 1 orchestrator foundation

Pack: `orchestrator-wave1`

## Implementation slices

### Slice 1 — Recovery safety (no automatic startup resume)
- `crates/fnscope-server/src/routing.rs`: removed `agent::recovery::spawn_auto_resume` from
  `build_router`; startup still runs wait engine, subagent suspend sweep and session inbox resume.
- `crates/fnscope-server/src/agent/recovery.rs`: removed `ResumePlan`, `plan_resumes`,
  `spawn_auto_resume`, `terminalize_exhausted`; kept request checkpointing and bounded in-process
  sidecar retry (`MAX_SIDECAR_RETRY_ATTEMPTS = 3`); module doc states parked turns are never
  auto-resumed on startup.
- `crates/fnscope-store/src/store/durability.rs`: `turn_recovery_summary` falls back to request
  checkpoint question/origin when no stored `summary` exists.
- Tests: `tests/part26.rs` asserts a suspended turn stays `suspended` with no model call after
  router start; new route test asserts suspended list/checkpoint summary and explicit discard;
  `agent/recovery_tests.rs` keeps checkpoint shape test and suspended-turn no-plan assertion.

### Slice 2 — Schema 39, clock/receipts ledger and wait/question metadata
- `crates/fnscope-store/src/store/schema.sql`: adds `session_waits.owner_key`,
  `ask_user_questions.owner_key`, `work_receipts`, `cadence_counters` and indexes.
- `crates/fnscope-store/src/store/migrations.rs`: idempotent ALTERs plus owner_key backfill from
  `assistant_sessions` (default `main`).
- `crates/fnscope-store/src/store/clock.rs` (+ `clock_tests.rs`): constants/types/methods and
  snapshot query; `crates/fnscope-store/src/lib.rs` bumps `STORE_SCHEMA_VERSION` to 39 and exports
  the module; `store/mod.rs` declares it.
- `crates/fnscope-store/src/store/forget.rs`: deletes project work receipts and cadence counters
  for canonical and derived scope keys.
- `crates/fnscope-store/src/store/assistant_helpers.rs`: `session_owner_key_in` helper;
  `orchestrator_threads.rs`/`ask_user_questions.rs` store and return `owner_key` on wait/question
  records; `target_session_tests.rs` covers main/watcher/legacy derivation.
- `crates/fnscope-server/src/agent/orchestrator_tools.rs` and `question_tool.rs`: additive
  `sessionId`/`ownerKey` fields in wait/question tool payloads; route views in
  `routes/orchestrator_routes.rs` and `routes/question_routes.rs` expose the same fields.
- `crates/fnscope-server/src/agent/clock_hooks.rs`: best-effort receipt producers for human input,
  edits, watcher nudges, worker runs and passing test commands.
- `crates/fnscope-server/src/assistant_helpers.rs`, `agent/tools/filesystem_parts/helpers.rs`,
  `watchers/persistence.rs`, `agent/subagents/worker.rs`,
  `agent/tools/terminal.rs` + `agent/run/registry.rs`: hook calls.
- `crates/fnscope-server/src/assistant_context/{clock,assemble,sections}.rs` + `mod.rs`: read-only
  clock prompt section (rank 52).
- `crates/fnscope-server/src/agent/clock_tool.rs` + `orchestrator_tools.rs` registration;
  `crates/fnscope-agent/src/controller/discovery.rs` core list adds `clock.get`;
  `crates/fnscope-agent/src/permission.rs` plan allowlist adds `clock.get`.

### Slice 3 — Naming/mode and engine parity
- `crates/fnscope-server/src/agent/guidance.rs` (+ `guidance_tests.rs`): `SubagentMode`,
  `conductor_rules`, `shared_rules`, `native_guidance_for_engine`; legacy boolean wrappers kept.
- `crates/fnscope-server/src/agent/prompt_assembler.rs`: shared rules in non-code static header;
  Project Conductor rules in non-code dynamic footer selected from advertised `agent.spawn`.
- `crates/fnscope-server/src/agent/opencode.rs`: sidecar system uses `SubagentMode::Native`.
- `crates/fnscope-server/src/agent/engine_parts/{details,helpers}.rs`: builtin descriptor
  `subagents: true`; external turn request gains `image` and capability-aware system guidance;
  `ExternalTurnInput.image` plus call sites in `lib.rs`, `watchers/engine.rs`, `agent/ab.rs`,
  and extras test.
- `crates/fnscope-server/src/assistant_entry.rs`: `image_engine_error` gates image requests before
  archiving; `lib.rs` removes obsolete branch-level image rejection and passes external image.
- Prompts/comments/labels: `Project Conductor` in `assistant_helpers.rs`, `lib.rs` error text,
  watcher instructions/context/types/checks, opencode/assistant/subagent comments; compaction
  scaffold accepts only `plan|build` (legacy reads as build); store/contract mode comments fixed.

### Slice 4 — Docs, origin pack, drift log
- `docs/orchestrator-master-spec.md`: naming lock, Era B completion, Wave 1 status updates.
- `docs/contract/rust-api.md` §68 additive contract; old §29 mode comment updated.
- `docs/features/orchestrator-wave1/` pack + `docs/decisions/0012-orchestrator-wave1-contracts.md`.
- `docs/drift.md` D-150/D-151/D-152 resolved entries after gates pass.
- `scripts/modularity-debt.txt`: tighten `crates/fnscope-server/src/lib.rs` ceiling after its
  line count changes.

## Verification

Targeted store and server tests, formatting, modularity and culture gates are recorded in
`docs/features/orchestrator-wave1/VERIFY-orchestrator-wave1.md`.
