# Wave 1 - bounded continuation nudge for open tasks

Branch: `feature/builtin-assistant-parity` (bottom of the stack) · Decision: A-5 in the goal ledger.
Origin pack: `docs/features/fnscope-agent/` (existing pack for `crates/fnscope-agent/`).

## Finding (evidence)

Baseline run 1 sealed `final` after 5 steps and 8 tool calls with only 4 schemas created while the
session task list still had open items (`baseline-run-1.md`). The controller accepted a text-only
reply unconditionally (`controller/mod.rs` final branches).

## Change

- `crates/fnscope-agent/src/controller/mod.rs`: when a text-only reply arrives and the task list
  has tasks that are not `completed`, the controller appends one `ThoughtSummary` ("Still
  unfinished: ...") plus a system tail message and continues the same turn. Bounded to
  `MAX_PENDING_TASK_NUDGES = 2`; afterwards the exact model text seals `final`. The nudge never
  rewrites the answer.
- Contract `docs/contract/rust-api.md` §35 and §37 updated to describe the bounded nudge.
- Tests: `an_open_todo_nudges_twice_then_keeps_the_exact_final_reply` (replaces the old
  never-block assertion) and `a_completed_task_list_does_not_nudge_a_final_reply`.

## OpenCode reference and surpass ledger

| Issue | OpenCode ref (v1.19.5) | Pattern adopted | How fnscope matches/beats |
| --- | --- | --- | --- |
| Text-only reply seals with open tasks | `packages/core/src/session/runner/llm.ts` `runTurnAttempt` (needsContinuation is set only by a local tool-call event, `185`/`257`/`354`) and legacy `packages/opencode/src/session/prompt.ts` `runLoop` (`1111-1130`); todo never forces continuation | Continuation stays evidence-driven; a text-only reply is terminal unless there is a specific reason | fnscope refuses to seal with silently-open tasks (bounded), while still guaranteeing termination; OpenCode relies on prompt text only |

## Gate

- `cargo test -p fnscope-agent --lib -- controller`: 31 passed, 0 failed (includes both new tests).
- Full branch gate and the live re-run: recorded in the goal ledger when run.
