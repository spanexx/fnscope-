# 0012 - Wave 1 orchestrator contracts: Project Conductor naming, no startup auto-resume, schema 39 clock ledger

Status: accepted 2027-01-02.

## Context

The grounded orchestrator-master-spec pass found five conflicts at `main` `cd9751c`:
startup auto-resumed suspended turns despite the no-silent-execution rule; "orchestrator"
named both the per-project main assistant and the future global coordinator; built-in
`EngineCapabilities.subagents` was false while `agent.spawn` tools were registered and
built-in prompts skipped `guidance.rs`; image support was rejected inside engine branches
after archive; and wait/question rows had no target-session owner metadata for Wave 4.

## Decisions

- **No automatic startup resume.** `routing.rs` no longer calls `spawn_auto_resume`;
  suspended turns keep APIs/UI Resume and Discard; checkpoint summaries fall back to the
  stored request question/origin. In-process OpenCode sidecar retry stays bounded while the
  process is live.
- **Naming and mode lock.** Global Orchestrator is the system-wide coordinator; Project
  Conductor is the per-project main assistant. Modes remain `plan | build`; legacy archived
  `orchestrator` scope mode reads as `build`.
- **Schema 39 ledger and target metadata.** Append-only `work_receipts` and
  `cadence_counters`; `owner_key` on `session_waits` and `ask_user_questions`; read-only
  `clock_snapshot` powers a prompt section and `clock.get`.
- **Engine parity.** Built-in declares `subagents: true`; guidance gains `SubagentMode`
  (`None`, `FnscopeTools`, `Native`) and Project Conductor rules; built-in prompts receive
  shared and conductor rules; image capability is checked before archive and external
  `fnscope-agent-v1` requests carry `image`. External durable child-session rows remain
  future work (parity contract documented only).

## Why

A crash cannot prove a stale turn is side-effect-free; explicit recovery is safer and
uniform. Distinct vocabulary and mode values stop contract drift. Capability flags and
prompts must match exposed tools, and rejecting unsupported image turns before archive avoids
half-written transcripts. The ledger/metadata seam lets later waves add daemon budgets and
per-worker routing without breaking existing main-session callers.

## Consequences

- Suspended turns no longer continue automatically after restart; users must use Resume or
  Discard.
- Schema 39 migrates existing rows in place; schema version tests move to 39.
- Built-in prompts are longer (shared rules + Project Conductor rules) outside code mode;
  code-mode instructions stay under their size cap.
- External adapters declaring `images: true` receive an `image` field; OpenCode rejects image
  turns early. External durable `agent.spawn` parity is not part of Wave 1.
